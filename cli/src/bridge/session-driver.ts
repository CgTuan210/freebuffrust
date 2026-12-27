import { getWebsiteUrl } from '@codebuff/sdk'

import { generateLoginUrl, pollLoginStatus } from '../login/login-flow'
import { useFreebuffCatalogStore, getFreebuffModelDirectory } from '../state/freebuff-catalog-store'
import {
  freebuffChatModel,
  selectFreebuffChatModel,
  useFreebuffChatStore,
} from '../state/freebuff-chat-store'
import {
  getSelectedFreebuffReasoningEffort,
  useFreebuffModelStore,
} from '../state/freebuff-model-store'
import { useFreebuffSessionStore } from '../state/freebuff-session-store'
import {
  getAuthTokenDetails,
  getUserCredentials,
  loadStoredAuthToken,
  logoutUser,
  saveUserCredentials,
} from '../utils/auth'
import { getFingerprintId } from '../utils/fingerprint'
import {
  startFreebuffModelCatalog,
  stopFreebuffModelCatalog,
} from '../utils/freebuff-model-catalog'
import {
  callFreebuffSession,
  holdsLiveFreebuffSlot,
} from '../utils/freebuff-session-api'
import { newFreebuffCliInstanceId } from '../utils/freebuff-session-identity'
import { logger } from '../utils/logger'
import { resetCodebuffClient } from '../utils/codebuff-client'
import { emitEvent } from './stdio'

export class BridgeSessionDriver {
  private unsubs: Array<() => void> = []
  private loginAborted = false
  private loginInFlight = false
  private started = false
  private loginUrl: string | undefined
  private loginStatusText: string | undefined
  private loginError: string | undefined

  async init(): Promise<void> {
    if (this.started) return
    this.started = true
    try {
      await loadStoredAuthToken()
    } catch {
      // Missing keychain/credentials simply leaves user signed out.
    }

    this.unsubs.push(
      useFreebuffSessionStore.subscribe(() => this.emitSession()),
      useFreebuffCatalogStore.subscribe(() => this.emitSession()),
      useFreebuffModelStore.subscribe(() => this.emitSession()),
      useFreebuffChatStore.subscribe(() => this.emitSession()),
    )

    const { token } = getAuthTokenDetails()
    if (token) {
      startFreebuffModelCatalog()
    }
  }

  isAuthenticated(): boolean {
    return Boolean(getAuthTokenDetails().token)
  }

  getUserPayload() {
    const user = getUserCredentials()
    if (!user) return undefined
    return {
      ...(user.id ? { id: user.id } : {}),
      name: user.name ?? '',
      email: user.email,
      ...(user.credits !== undefined ? { credits: user.credits } : {}),
    }
  }

  emitAuth(): void {
    emitEvent('auth_updated', {
      authenticated: this.isAuthenticated(),
      ...(this.getUserPayload() ? { user: this.getUserPayload() } : {}),
      ...(this.loginUrl ? { login_url: this.loginUrl } : {}),
      ...(this.loginStatusText ? { status: this.loginStatusText } : {}),
      ...(this.loginError ? { error: this.loginError } : {}),
    })
  }

  emitSession(): void {
    const sessionState = useFreebuffSessionStore.getState()
    const catalogState = useFreebuffCatalogStore.getState()
    const modelState = useFreebuffModelStore.getState()
    const chatState = useFreebuffChatStore.getState()
    const session = sessionState.session
    const directory = getFreebuffModelDirectory()

    const accessTier =
      session && 'accessTier' in session ? session.accessTier : undefined
    const hasPaidSubscription = Boolean(
      session && 'subscription' in session && (session as { subscription?: { tierId?: string } }).subscription?.tierId,
    )
    const now = new Date()
    const models = directory
      .pickerModels(accessTier, hasPaidSubscription)
      .map((opt) => {
        const efforts = directory.efforts(opt.id) ?? []
        const defaultEffort = directory.defaultEffort(opt.id) ?? undefined
        return {
          id: opt.id,
          label: opt.displayName ?? opt.id,
          ...(opt.description ? { description: opt.description } : {}),
          reasoning_efforts: [...efforts],
          ...(defaultEffort ? { default_reasoning_effort: defaultEffort } : {}),
          free: Boolean((opt as { free?: boolean }).free),
          available: directory.isAvailable(opt.id, now),
        }
      })

    const activeModel =
      session && session.status === 'active' ? session.model : undefined
    const selectedModel = freebuffChatModel()
    const effort = getSelectedFreebuffReasoningEffort(selectedModel)

    emitEvent('session_updated', {
      ...(session?.status ? { status: session.status } : {}),
      ...(activeModel ? { active_model: activeModel } : {}),
      selected_model: selectedModel,
      ...(effort ? { reasoning_effort: effort } : {}),
      ...(session && 'expiresAt' in session && session.expiresAt
        ? { expires_at: String(session.expiresAt) }
        : {}),
      ...(session && 'position' in session && typeof session.position === 'number'
        ? { queue_position: session.position }
        : {}),
      ...(sessionState.lastRefund !== null ? { refund: sessionState.lastRefund } : {}),
      catalog_mode: catalogState.catalog !== null,
      models,
      ...(chatState.admission?.phase
        ? { admission_phase: chatState.admission.phase }
        : {}),
      ...(chatState.admission?.message
        ? { admission_message: chatState.admission.message }
        : {}),
      admission_choose_model: Boolean(chatState.admission?.chooseModel),
      ...(sessionState.failure?.message
        ? { failure_message: sessionState.failure.message }
        : {}),
      slot_active: holdsLiveFreebuffSlot(session),
    })

    // Ensure modelStore unused reference stays clear of strict unused checks.
    void modelState.selectedModel
  }

  async startLogin(): Promise<void> {
    if (this.loginInFlight) return
    this.loginInFlight = true
    this.loginAborted = false
    this.loginError = undefined
    this.loginStatusText = 'Requesting sign-in URL...'
    this.emitAuth()

    try {
      const fingerprintId = await getFingerprintId()
      const baseUrl = getWebsiteUrl()
      const code = await generateLoginUrl(
        { logger },
        { baseUrl, fingerprintId, via: 'modal' },
      )
      this.loginUrl = code.loginUrl
      this.loginStatusText = 'Waiting for browser sign-in...'
      this.emitAuth()

      // Best-effort browser open (no error if headless).
      try {
        const openMod = await import('open')
        await openMod.default(code.loginUrl)
      } catch {
        // User can copy the loginUrl shown in the desktop UI.
      }

      const result = await pollLoginStatus(
        {
          logger,
          sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
        },
        {
          baseUrl,
          fingerprintId,
          fingerprintHash: code.fingerprintHash,
          expiresAt: code.expiresAt,
          shouldContinue: () => !this.loginAborted,
          via: 'modal',
        },
      )

      if (result.status === 'success') {
        const userRecord = result.user as {
          id?: string
          name?: string | null
          email?: string
          authToken?: string
          credits?: number
        }
        if (userRecord.authToken && userRecord.email) {
          saveUserCredentials({
            id: userRecord.id,
            name: userRecord.name ?? '',
            email: userRecord.email,
            authToken: userRecord.authToken,
            fingerprintId,
            fingerprintHash: code.fingerprintHash,
            credits: userRecord.credits,
          })
          resetCodebuffClient()
          startFreebuffModelCatalog()
        }
        this.loginUrl = undefined
        this.loginStatusText = 'Signed in'
      } else if (result.status === 'timeout') {
        this.loginError = 'Sign-in timed out. Please try again.'
        this.loginStatusText = undefined
      } else {
        this.loginStatusText = 'Sign-in cancelled'
      }
    } catch (err) {
      this.loginError = err instanceof Error ? err.message : String(err)
      this.loginStatusText = undefined
    } finally {
      this.loginInFlight = false
      this.emitAuth()
      this.emitSession()
    }
  }

  cancelLogin(): void {
    this.loginAborted = true
    this.loginStatusText = 'Cancelling...'
    this.emitAuth()
  }

  async logout(): Promise<void> {
    this.loginAborted = true
    stopFreebuffModelCatalog()
    await useFreebuffSessionStore.getState().releaseSlot()
    await logoutUser()
    resetCodebuffClient()
    this.loginUrl = undefined
    this.loginStatusText = undefined
    this.loginError = undefined
    this.emitAuth()
    this.emitSession()
  }

  async refreshSession(): Promise<void> {
    const { token } = getAuthTokenDetails()
    if (!token) {
      this.emitSession()
      return
    }
    try {
      const response = await callFreebuffSession('GET', token)
      useFreebuffSessionStore.getState().setSession(response as any)
      useFreebuffSessionStore.getState().setFailure(null)
    } catch (err) {
      useFreebuffSessionStore.getState().setFailure({
        type: 'other',
        message: err instanceof Error ? err.message : String(err),
        retry: null,
        outcomeUnknown: false,
      })
    }
    this.emitSession()
  }

  selectModel(model: string): void {
    selectFreebuffChatModel(model)
    this.emitSession()
  }

  setReasoningEffort(model: string, effort: string | null): void {
    useFreebuffModelStore
      .getState()
      .setReasoningEffort(model, (effort ?? undefined) as any)
    this.emitSession()
  }

  async confirmAdmission(): Promise<void> {
    const { token } = getAuthTokenDetails()
    if (!token) {
      emitEvent('ui_signal', { toast: 'Sign in or configure BYOK before starting a session.' })
      return
    }
    const model = freebuffChatModel()
    const instanceId = newFreebuffCliInstanceId()
    useFreebuffChatStore.setState({
      admission: { phase: 'starting', model },
    })
    try {
      const response = await callFreebuffSession('POST', token, {
        instanceId,
        model,
      })
      useFreebuffSessionStore.getState().setSession(response as any)
      useFreebuffChatStore.setState({ admission: null, nextModel: null })
    } catch (err) {
      useFreebuffChatStore.setState({
        admission: {
          phase: 'failed',
          model,
          message: err instanceof Error ? err.message : String(err),
        },
      })
    }
    this.emitSession()
  }

  async endSession(): Promise<void> {
    await useFreebuffSessionStore.getState().releaseSlot()
    useFreebuffSessionStore.getState().setSession(null)
    useFreebuffChatStore.setState({ admission: null })
    this.emitSession()
  }

  dispose(): void {
    this.loginAborted = true
    stopFreebuffModelCatalog()
    for (const unsub of this.unsubs) {
      try {
        unsub()
      } catch {}
    }
    this.unsubs = []
  }
}
