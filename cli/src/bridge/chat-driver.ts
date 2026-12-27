import { execFile } from 'child_process'
import { promisify } from 'util'
import * as fs from 'fs'
import * as os from 'os'
import * as path from 'path'
import { randomUUID } from 'node:crypto'

import { AskUserBridge } from '@codebuff/common/utils/ask-user-bridge'

import {
  collectProcessDiagnostics,
  formatProcessDiagnostics,
} from '../commands/process-diagnostics'
import { routeUserPrompt, runBashCommand } from '../commands/router'
import type { RouterParams } from '../commands/command-registry'
import { getSlashCommandsWithSkills } from '../data/slash-commands'
import { createStreamController } from '../hooks/stream-state'
import {
  getCurrentChatId,
  getProjectRoot,
  setCurrentChatId,
  setProjectRoot,
  startNewChat,
  tryGetProjectRoot,
} from '../project-files'
import { useChatStore } from '../state/chat-store'
import { useFreebuffSessionStore } from '../state/freebuff-session-store'
import {
  clearActiveRun,
  registerActiveRun,
  stopActiveRun,
} from '../utils/active-run'
import {
  describeByokConnection,
  getCliByokStore,
  resolveByokConnection,
  selectedByokConnection,
  useByokSelectionStore,
} from '../utils/byok'
import { deleteChatSession, getAllChats } from '../utils/chat-history'
import { getCodebuffClient, resetCodebuffClient } from '../utils/codebuff-client'
import { createEventHandlerState } from '../utils/create-event-handler-state'
import { createRunConfig } from '../utils/create-run-config'
import { getAgentIdForMode } from '../utils/freebuff-agent-selection'
import { runWithFreebuffCatalogStaleRetry } from '../utils/freebuff-model-catalog'
import {
  clientDescriptorMetadata,
  freebuffSessionMetadata,
} from '../utils/freebuff-session-identity'
import { findGitRoot } from '../utils/git'
import {
  getLoadedAgentsData,
  initializeAgentRegistry,
  loadAgentDefinitions,
} from '../utils/local-agent-registry'
import { logger } from '../utils/logger'
import { appendTextToRootStream } from '../utils/block-operations'
import type { MessageUpdater, RootTextDelta } from '../utils/message-updater'
import { shouldShowProjectPicker } from '../utils/project-picker'
import { loadRecentProjects, saveRecentProject } from '../utils/recent-projects'
import {
  flushLiveChatState,
  loadMostRecentChatState,
  resolveCurrentChatDir,
  saveChatState,
  scheduleCheckpointSave,
} from '../utils/run-state-storage'
import {
  createAiMessageShell,
  createErrorMessage,
  sanitizeRestoredMessages,
} from '../utils/send-message-helpers'
import { getLoadedSkills, initializeSkillRegistry } from '../utils/skill-registry'
import {
  activateSteering,
  deactivateSteering,
  drainSteeringMessages,
} from '../utils/steering-buffer'
import { loadSettings } from '../utils/settings'
import { getUserMessage } from '../utils/message-history'
import { handleByokCommand } from '../commands/byok'
import { initAnalytics } from '../utils/analytics'
import { initTimestampFormatter } from '../utils/helpers'

import type { ChatMessage, ContentBlock } from '../types/chat'
import type { PendingAttachment } from '../types/store'
import {
  fromWireAttachments,
  serializeChatMessage,
  serializeContentBlock,
  type WireAttachment,
} from './protocol'
import { BridgeSessionDriver } from './session-driver'
import { emitEvent, emitToolRequest } from './stdio'

const execFileAsync = promisify(execFile)

type BridgeQueuedItem = {
  id: string
  content: string
  attachments: PendingAttachment[]
}

const STREAM_FLUSH_MS = 25

export class BridgeChatDriver {
  private unsubs: Array<() => void> = []
  private queue: BridgeQueuedItem[] = []
  private queuePaused = false
  private isStreaming = false
  private streamMessageIdRef: { current: string | null } = { current: null }
  private isChainInProgressRef: { current: boolean } = { current: false }
  private inputValue = ''
  private lastMessagesById = new Map<string, ChatMessage>()
  private lastTodoJson = ''
  private suppressingTextBlockBroadcast = false
  private deltaTimers = new Map<string, ReturnType<typeof setTimeout>>()
  private pendingDeltas: Array<{
    message_id: string
    kind: 'text' | 'reasoning'
    text: string
    agent_id?: string
  }> = []
  private askUnsub: (() => void) | null = null
  private pendingToolCalls = new Map<
    string,
    { resolve: (value: unknown) => void; reject: (err: Error) => void }
  >()
  private nextToolReqSeq = 1

  constructor(private readonly sessionDriver: BridgeSessionDriver) {}

  async initialize(opts: {
    cwd?: string
    continueChat?: boolean
    continueChatId?: string
  }): Promise<void> {
    const startCwd = opts.cwd ? path.resolve(opts.cwd) : process.cwd()
    const validCwd = fs.existsSync(startCwd) ? startCwd : process.cwd()
    process.chdir(validCwd)
    setProjectRoot(validCwd)
    try {
      initAnalytics()
    } catch {
      // Analytics must never block headless startup.
    }
    initTimestampFormatter()
    saveRecentProject(validCwd)

    await Promise.allSettled([
      initializeAgentRegistry({ cwd: validCwd }),
      initializeSkillRegistry(),
    ])

    // Sync Zustand mutations to compact wire events.
    this.unsubs.push(
      useChatStore.subscribe((state, prev) => {
        if (state.messages !== prev.messages) {
          this.diffAndEmitMessages(prev.messages, state.messages)
        }
        if (
          state.isRetrying !== prev.isRetrying ||
          state.isCapacityWait !== prev.isCapacityWait ||
          state.activeSubagents !== prev.activeSubagents
        ) {
          this.emitStreamStatus()
        }
      }),
      useByokSelectionStore.subscribe(() => {
        void this.emitByokStatus()
      }),
    )

    this.askUnsub = AskUserBridge.subscribe((req) => {
      if (!req) {
        emitEvent('ask_user_cleared')
        return
      }
      emitEvent('ask_user_requested', {
        tool_call_id: req.toolCallId,
        questions: req.questions.map((q) => ({
          question: q.question,
          ...(q.header ? { header: q.header } : {}),
          options: (q.options ?? []).map((o) =>
            typeof o === 'string'
              ? { label: o }
              : { label: o.label, ...(o.description ? { description: o.description } : {}) },
          ),
          multi_select: Boolean(q.multiSelect),
        })),
      })
    })

    if (opts.continueChat || opts.continueChatId) {
      await this.tryLoadChat(opts.continueChatId)
    }

    this.emitReady()
    this.sessionDriver.emitAuth()
    this.sessionDriver.emitSession()
    void this.emitByokStatus()
    this.emitQueue()
  }

  private emitReady(): void {
    const cwd = tryGetProjectRoot() ?? process.cwd()
    const gitRoot = findGitRoot({ cwd })
    const skillsMap = getLoadedSkills()
    const slashCommands = getSlashCommandsWithSkills(skillsMap).map((cmd) => ({
      id: cmd.id,
      label: cmd.label,
      description: cmd.description,
      aliases: cmd.aliases ?? [],
      is_skill: cmd.id.startsWith('skill:'),
    }))
    const skills = Object.values(skillsMap).map((s) => ({
      name: s.name,
      description: s.description,
    }))
    const loadedAgents = getLoadedAgentsData()
    const agents = (loadedAgents?.agents ?? []).map((a) => ({
      id: a.id,
      display_name: a.displayName || a.id,
    }))
    const selectedByok = selectedByokConnection()
    const settings = loadSettings()

    emitEvent('ready', {
      cwd,
      ...(gitRoot ? { git_root: gitRoot } : {}),
      show_project_picker: shouldShowProjectPicker(cwd, os.homedir()),
      recent_projects: loadRecentProjects().map((p) => ({
        path: p.path,
        last_opened: p.lastOpened,
      })),
      authenticated: this.sessionDriver.isAuthenticated(),
      ...(this.sessionDriver.getUserPayload()
        ? { user: this.sessionDriver.getUserPayload() }
        : {}),
      ...(selectedByok
        ? {
            byok: {
              id: selectedByok.id,
              revision: selectedByok.revision,
              provider: selectedByok.provider,
              model: selectedByok.model,
            },
          }
        : {}),
      slash_commands: slashCommands,
      skills,
      agents,
      theme_preset: (settings as { theme?: string }).theme ?? 'dark',
    })
  }

  async selectProject(projectPath: string): Promise<void> {
    const resolved = path.resolve(projectPath)
    if (!fs.existsSync(resolved) || !fs.statSync(resolved).isDirectory()) {
      throw new Error(`Project directory does not exist: ${resolved}`)
    }
    stopActiveRun('new-chat')
    process.chdir(resolved)
    setProjectRoot(resolved)
    saveRecentProject(resolved)
    resetCodebuffClient()
    startNewChat()
    useChatStore.getState().reset()
    this.lastMessagesById.clear()
    await Promise.allSettled([
      initializeAgentRegistry({ cwd: resolved }),
      initializeSkillRegistry(),
    ])
    this.emitReady()
    this.emitSnapshot()
    this.listHistory()
  }

  private async tryLoadChat(chatId?: string): Promise<void> {
    try {
      const loaded = await loadMostRecentChatState(chatId)
      if (loaded) {
        const sanitized = sanitizeRestoredMessages(loaded.messages)
        useChatStore.getState().setMessages(sanitized)
        useChatStore.getState().setRunState(loaded.runState)
        if (loaded.chatId) {
          setCurrentChatId(loaded.chatId)
        }
        this.emitSnapshot()
      }
    } catch (err) {
      logger.warn({ err: String(err) }, '[bridge] failed to restore chat')
    }
  }

  private emitSnapshot(): void {
    const state = useChatStore.getState()
    this.lastMessagesById.clear()
    for (const msg of state.messages) {
      this.lastMessagesById.set(msg.id, msg)
    }
    emitEvent('messages_snapshot', {
      chat_id: getCurrentChatId(),
      ...(state.chatTitle?.title ? { title: state.chatTitle.title } : {}),
      messages: state.messages.map(serializeChatMessage),
    })
    this.scanTodos(state.messages)
  }

  private diffAndEmitMessages(prev: ChatMessage[], next: ChatMessage[]): void {
    // Detect structural resets (e.g. /new or history resume).
    if (next.length < prev.length || (next.length > 0 && prev.length > 0 && next[0].id !== prev[0].id)) {
      this.emitSnapshot()
      return
    }

    for (const msg of next) {
      const old = this.lastMessagesById.get(msg.id)
      if (!old) {
        this.lastMessagesById.set(msg.id, msg)
        emitEvent('message_added', { message: serializeChatMessage(msg) })
        continue
      }
      if (old !== msg) {
        this.lastMessagesById.set(msg.id, msg)
        if (!this.suppressingTextBlockBroadcast) {
          const oldBlocks = old.blocks ?? []
          const nextBlocks = msg.blocks ?? []
          for (let i = 0; i < nextBlocks.length; i++) {
            if (oldBlocks[i] !== nextBlocks[i]) {
              emitEvent('block_upserted', {
                message_id: msg.id,
                block_index: i,
                block: serializeContentBlock(nextBlocks[i]),
              })
            }
          }
        }
        if (old.isComplete !== msg.isComplete || old.userError !== msg.userError) {
          emitEvent('message_completed', {
            message_id: msg.id,
            is_complete: Boolean(msg.isComplete),
            ...(msg.credits !== undefined ? { credits: msg.credits } : {}),
            ...(msg.userError ? { error: msg.userError } : {}),
          })
        }
      }
    }
    this.scanTodos(next)
  }

  private scanTodos(messages: ChatMessage[]): void {
    let latestTodos: Array<{ task: string; completed: boolean }> | null = null
    const visit = (blocks: ContentBlock[] | undefined) => {
      if (!blocks) return
      for (const b of blocks) {
        if (b.type === 'tool' && b.toolName === 'write_todos' && b.input?.todos && Array.isArray(b.input.todos)) {
          latestTodos = b.input.todos.map((t: any) => ({
            task: String(t?.task ?? t?.content ?? ''),
            completed: Boolean(t?.completed ?? t?.status === 'completed'),
          }))
        } else if (b.type === 'agent' && b.blocks) {
          visit(b.blocks)
        }
      }
    }
    for (const msg of messages) visit(msg.blocks)
    if (latestTodos) {
      const json = JSON.stringify(latestTodos)
      if (json !== this.lastTodoJson) {
        this.lastTodoJson = json
        emitEvent('todo_updated', { items: latestTodos })
      }
    }
  }

  private queueDelta(
    messageId: string,
    kind: 'text' | 'reasoning',
    text: string,
    agentId?: string,
  ): void {
    if (!text) return
    const last = this.pendingDeltas[this.pendingDeltas.length - 1]
    if (
      last &&
      last.message_id === messageId &&
      last.kind === kind &&
      last.agent_id === agentId
    ) {
      last.text += text
    } else {
      this.pendingDeltas.push({
        message_id: messageId,
        kind,
        text,
        ...(agentId ? { agent_id: agentId } : {}),
      })
    }
    if (!this.deltaTimers.has(messageId)) {
      const timer = setTimeout(() => {
        this.flushDeltas()
      }, STREAM_FLUSH_MS)
      this.deltaTimers.set(messageId, timer)
    }
  }

  private flushDeltas(): void {
    for (const timer of this.deltaTimers.values()) clearTimeout(timer)
    this.deltaTimers.clear()
    if (this.pendingDeltas.length === 0) return
    const batch = this.pendingDeltas
    this.pendingDeltas = []
    for (const item of batch) {
      emitEvent('stream_delta', item)
    }
  }

  private emitStreamStatus(): void {
    const state = useChatStore.getState()
    const status = this.isStreaming
      ? 'streaming'
      : this.isChainInProgressRef.current
        ? 'waiting'
        : 'idle'
    emitEvent('stream_status_changed', {
      status,
      is_retrying: state.isRetrying,
      is_capacity_wait: state.isCapacityWait,
      active_subagents: Array.from(state.activeSubagents),
    })
  }

  private emitQueue(): void {
    emitEvent('queue_updated', {
      items: this.queue.map((item) => ({
        id: item.id,
        content: item.content,
        attachment_count: item.attachments.length,
      })),
      paused: this.queuePaused,
    })
  }

  private createRouterParams(input: string): RouterParams {
    this.inputValue = input
    const store = useChatStore.getState()
    return {
      agentMode: store.agentMode,
      inputRef: { current: null },
      inputValue: input,
      isChainInProgressRef: this.isChainInProgressRef,
      isStreaming: this.isStreaming,
      logoutMutation: {
        mutate: () => void this.sessionDriver.logout(),
        mutateAsync: async () => {
          await this.sessionDriver.logout()
          return true
        },
      } as any,
      streamMessageIdRef: this.streamMessageIdRef,
      addToQueue: (content, attachments) => {
        this.queueAdd(content, attachments)
      },
      hasQueuedMessages: () => this.queue.length > 0,
      clearMessages: () => {
        useChatStore.getState().setMessages([])
        this.emitSnapshot()
      },
      saveToHistory: () => {},
      scrollToLatest: () => {},
      sendMessage: async (args) => {
        await this.executePrompt(args.content, args.attachments ?? [])
      },
      setCanProcessQueue: (value) => {
        const next = typeof value === 'function' ? value(!this.queuePaused) : value
        this.queuePaused = !next
        this.emitQueue()
      },
      setInputFocused: () => {},
      setInputValue: () => {},
      setIsAuthenticated: () => {
        this.sessionDriver.emitAuth()
      },
      setMessages: (updater) => {
        useChatStore.getState().setMessages(updater as any)
      },
      setUser: () => {
        this.sessionDriver.emitAuth()
      },
    }
  }

  async runSlashCommand(input: string): Promise<void> {
    const trimmed = input.trim()
    if (!trimmed) return
    const result = await routeUserPrompt(this.createRouterParams(trimmed))
    if (result) {
      if (result.openChatHistory) {
        this.listHistory()
        emitEvent('ui_signal', { open_panel: 'history' })
      } else if (result.openReviewScreen) {
        await this.getReviewDiff()
        emitEvent('ui_signal', { open_panel: 'review' })
      } else if (result.openQueuePanel) {
        this.emitQueue()
        emitEvent('ui_signal', { open_panel: 'queue' })
      } else if (result.openTodoPanel) {
        emitEvent('ui_signal', { open_panel: 'todo' })
      } else if (result.openFeedbackMode) {
        emitEvent('ui_signal', { open_panel: 'feedback' })
      }
    }
  }

  async sendMessage(content: string, attachments?: WireAttachment[]): Promise<void> {
    const parsedAttachments = fromWireAttachments(attachments)
    const trimmed = content.trim()
    if (trimmed.startsWith('/')) {
      await this.runSlashCommand(trimmed)
      return
    }
    if (trimmed.startsWith('!') && trimmed.length > 1) {
      runBashCommand(trimmed.slice(1))
      return
    }
    if (this.isStreaming || this.isChainInProgressRef.current) {
      this.queueAdd(content, parsedAttachments)
      emitEvent('ui_signal', { toast: 'Added message to queue' })
      return
    }
    await this.executePrompt(content, parsedAttachments)
  }

  runBash(command: string): void {
    runBashCommand(command)
  }

  private async executePrompt(
    prompt: string,
    attachments: PendingAttachment[],
  ): Promise<void> {
    let effectivePrompt = prompt
    if (attachments.length > 0) {
      const blocks: string[] = []
      for (const att of attachments) {
        if (att.kind === 'file' && !att.isDirectory && att.content) {
          blocks.push(`<attached_file path="${att.path}">\n${att.content}\n</attached_file>`)
        } else if (att.kind === 'text' && att.content) {
          blocks.push(`<attached_text>\n${att.content}\n</attached_text>`)
        } else if (att.kind === 'file' && att.isDirectory) {
          blocks.push(`<attached_directory path="${att.path}" />`)
        } else if (att.kind === 'image') {
          blocks.push(`<attached_image path="${att.path}" name="${att.filename}" />`)
        }
      }
      if (blocks.length > 0) {
        effectivePrompt = `${prompt}\n\n${blocks.join('\n\n')}`
      }
    }
    prompt = effectivePrompt
    const selectedByok = selectedByokConnection()
    let byokResolved = undefined
    if (selectedByok) {
      try {
        byokResolved = await resolveByokConnection(selectedByok)
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err)
        emitEvent('error', { message: `BYOK credential error: ${msg}` })
        return
      }
    }

    const client = await getCodebuffClient(byokResolved ? { byok: byokResolved } : {})
    if (!client) {
      const store = useChatStore.getState()
      const errMsg = createErrorMessage(
        'Not signed in and no BYOK provider configured. Sign in or run `/byok` to configure an API key.',
      )
      store.setMessages((prev) => [...prev, getUserMessage(prompt), errMsg])
      return
    }

    const ownerId = `bridge-run-${randomUUID()}`
    const abortController = new AbortController()
    const streamRefs = createStreamController()
    const aiMessage = createAiMessageShell({ id: `ai-${randomUUID()}` })
    const userMessage = getUserMessage(prompt)

    this.isStreaming = false
    this.isChainInProgressRef.current = true
    this.streamMessageIdRef.current = aiMessage.id
    this.emitStreamStatus()

    const chatStore = useChatStore.getState()
    chatStore.setMessages((prev) => [...prev, userMessage, aiMessage])

    const chatDir = resolveCurrentChatDir()
    const hasReceivedContentRef = { current: false }
    let streamTextAccum = ''

    const updater: MessageUpdater = {
      updateAiMessage: (fn) => {
        useChatStore.getState().setMessages((prev) =>
          prev.map((m) => (m.id === aiMessage.id ? fn(m) : m)),
        )
      },
      updateAiMessageBlocks: (blockUpdater) => {
        useChatStore.getState().setMessages((prev) =>
          prev.map((m) =>
            m.id === aiMessage.id
              ? { ...m, blocks: blockUpdater(m.blocks ?? []) }
              : m,
          ),
        )
      },
      appendRootText: (delta: RootTextDelta) => {
        streamTextAccum += delta.text
        this.queueDelta(aiMessage.id, delta.type, delta.text)
        try {
          this.suppressingTextBlockBroadcast = true
          useChatStore.getState().setMessages((prev) =>
            prev.map((m) =>
              m.id === aiMessage.id
                ? { ...m, blocks: appendTextToRootStream(m.blocks ?? [], delta) }
                : m,
            ),
          )
        } finally {
          this.suppressingTextBlockBroadcast = false
        }
      },
      markComplete: (metadata) => {
        this.flushDeltas()
        useChatStore.getState().setMessages((prev) =>
          prev.map((m) =>
            m.id === aiMessage.id ? { ...m, ...metadata, isComplete: true } : m,
          ),
        )
      },
      setError: (message) => {
        this.flushDeltas()
        useChatStore.getState().setMessages((prev) =>
          prev.map((m) =>
            m.id === aiMessage.id
              ? { ...m, userError: message, isComplete: true }
              : m,
          ),
        )
      },
      clearUserError: () => {
        useChatStore.getState().setMessages((prev) =>
          prev.map((m) =>
            m.id === aiMessage.id ? { ...m, userError: undefined } : m,
          ),
        )
      },
      addBlock: (block) => {
        useChatStore.getState().setMessages((prev) =>
          prev.map((m) =>
            m.id === aiMessage.id
              ? { ...m, blocks: [...(m.blocks ?? []), block] }
              : m,
          ),
        )
      },
    }

    const eventHandlerState = createEventHandlerState({
      isActive: () => this.streamMessageIdRef.current === aiMessage.id,
      streamRefs,
      setStreamingAgents: (fn) => useChatStore.getState().setStreamingAgents(fn),
      setStreamStatus: (status) => {
        this.isStreaming = status === 'streaming'
        this.emitStreamStatus()
      },
      aiMessageId: aiMessage.id,
      updater,
      hasReceivedContentRef,
      addActiveSubagent: (id) =>
        useChatStore.getState().setActiveSubagents((prev) => {
          const next = new Set(prev)
          next.add(id)
          return next
        }),
      removeActiveSubagent: (id) =>
        useChatStore.getState().setActiveSubagents((prev) => {
          const next = new Set(prev)
          next.delete(id)
          return next
        }),
      logger,
      setIsRetrying: (retrying) => useChatStore.getState().setIsRetrying(retrying),
      onTotalCost: (cost) => useChatStore.getState().addSessionCredits(cost),
    })

    registerActiveRun(ownerId, {
      abortController,
      pauseQueueIfPending: () => {
        this.queuePaused = true
        this.emitQueue()
      },
      discardQueue: () => this.queueClear(),
      setCanProcessQueue: (can) => {
        this.queuePaused = !can
        this.emitQueue()
      },
    } as any)
    activateSteering(ownerId)

    try {
      const agentId = getAgentIdForMode()
      const session = useFreebuffSessionStore.getState().session
      const extraCodebuffMetadata: Record<string, string> = {
        ...clientDescriptorMetadata(),
        ...(session && 'instanceId' in session && session.instanceId
          ? freebuffSessionMetadata(session.instanceId)
          : {}),
      }

      const runConfig = createRunConfig({
        logger,
        agent: agentId,
        prompt,
        content: undefined,
        previousRunState: useChatStore.getState().runState,
        agentDefinitions: loadAgentDefinitions(),
        eventHandlerState,
        signal: abortController.signal,
        costMode: byokResolved ? undefined : 'free',
        byok: byokResolved,
        extraCodebuffMetadata,
        drainSteeringMessages: () => drainSteeringMessages(ownerId).map((e) => e.text),
        onStateSnapshot: (runState) => {
          scheduleCheckpointSave(runState, useChatStore.getState().messages, chatDir)
        },
      })

      const runOptions = {
        ...runConfig,
        ...(process.env.FREEBUFF_NATIVE_TOOLS === '1'
          ? { overrideTools: this.buildNativeOverrideTools() }
          : {}),
      }

      const runResult = await runWithFreebuffCatalogStaleRetry({
        run: () => client.run(runOptions as Parameters<typeof client.run>[0]),
        isRetryable: () => !abortController.signal.aborted,
      })

      if (runResult) {
        useChatStore.getState().setRunState(runResult)
        saveChatState(runResult, useChatStore.getState().messages, chatDir)
      }
      updater.markComplete()
    } catch (err) {
      if (abortController.signal.aborted) {
        updater.markComplete()
      } else {
        updater.setError(err instanceof Error ? err.message : String(err))
      }
    } finally {
      void streamTextAccum
      this.flushDeltas()
      deactivateSteering(ownerId)
      clearActiveRun(ownerId)
      this.isStreaming = false
      this.isChainInProgressRef.current = false
      this.streamMessageIdRef.current = null
      this.emitStreamStatus()
      this.maybeDrainQueue()
    }
  }

  handleToolResponse(
    id: string,
    ok: boolean,
    result?: unknown,
    error?: string,
  ): void {
    const entry = this.pendingToolCalls.get(id)
    if (!entry) return
    this.pendingToolCalls.delete(id)
    if (ok) {
      entry.resolve(result)
    } else {
      entry.reject(new Error(error ?? `Native tool request ${id} failed`))
    }
  }

  async invokeNativeTool(toolName: string, input: unknown): Promise<unknown> {
    const id = `nt-${this.nextToolReqSeq++}`
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        if (this.pendingToolCalls.delete(id)) {
          reject(new Error(`Native tool ${toolName} timed out`))
        }
      }, 60_000)
      this.pendingToolCalls.set(id, {
        resolve: (value) => {
          clearTimeout(timer)
          resolve(value)
        },
        reject: (err) => {
          clearTimeout(timer)
          reject(err)
        },
      })
      emitToolRequest(id, toolName, input)
    })
  }

  buildNativeOverrideTools(): Record<string, (input: any) => Promise<any>> {
    const wrapJson = async (toolName: string, input: unknown) => {
      const result = await this.invokeNativeTool(toolName, input)
      return [{ type: 'json' as const, value: result }]
    }
    return {
      read_files: async (input: {
        filePaths: string[]
        fileWindows?: Record<string, Array<{ startLine: number; endLine: number }>>
        fullContent?: true
      }) => {
        const res = await this.invokeNativeTool('read_files', input)
        return (res && typeof res === 'object' ? res : {}) as Record<string, string | null>
      },
      code_search: (input) => wrapJson('code_search', input),
      glob: (input) => wrapJson('glob', input),
      list_directory: (input) => wrapJson('list_directory', input),
      apply_patch: (input) => wrapJson('apply_patch', input),
    }
  }

  stopRun(): void {
    stopActiveRun('user-interrupt')
    this.flushDeltas()
    this.isStreaming = false
    this.isChainInProgressRef.current = false
    this.emitStreamStatus()
  }

  respondAskUser(
    toolCallId: string,
    answers: Array<{
      question_index: number
      selected_option?: string
      selected_options?: string[]
      other_text?: string
    }>,
    skipped: boolean,
  ): void {
    void toolCallId
    AskUserBridge.submit({
      answers: answers.map((a) => ({
        questionIndex: a.question_index,
        ...(a.selected_option !== undefined ? { selectedOption: a.selected_option } : {}),
        ...(a.selected_options !== undefined ? { selectedOptions: a.selected_options } : {}),
        ...(a.other_text !== undefined ? { otherText: a.other_text } : {}),
      })),
      skipped,
    })
    emitEvent('ask_user_cleared')
  }

  listHistory(): void {
    const entries = getAllChats(500).map((entry) => ({
      chat_id: entry.chatId,
      ...(entry.title ? { title: entry.title } : {}),
      last_prompt: entry.lastPrompt,
      timestamp_ms: entry.timestamp.getTime(),
      message_count: entry.messageCount,
      unreadable: Boolean(entry.unreadable),
    }))
    emitEvent('history_list', { entries })
  }

  async resumeChat(chatId: string): Promise<void> {
    stopActiveRun('history-resume')
    useChatStore.getState().reset()
    await this.tryLoadChat(chatId)
  }

  deleteChat(chatId: string): void {
    deleteChatSession(chatId)
    this.listHistory()
  }

  newChat(): void {
    stopActiveRun('new-chat')
    startNewChat()
    useChatStore.getState().reset()
    this.lastMessagesById.clear()
    this.lastTodoJson = ''
    this.emitSnapshot()
    emitEvent('todo_updated', { items: [] })
  }

  queueAdd(content: string, attachments: PendingAttachment[] = []): void {
    if (!content.trim() && attachments.length === 0) return
    this.queue.push({ id: randomUUID(), content, attachments })
    this.emitQueue()
  }

  queueEdit(id: string, content: string): void {
    const item = this.queue.find((q) => q.id === id)
    if (item) {
      item.content = content
      this.emitQueue()
    }
  }

  queueRemove(id: string): void {
    this.queue = this.queue.filter((q) => q.id !== id)
    this.emitQueue()
  }

  queueMove(id: string, toIndex: number): void {
    const fromIndex = this.queue.findIndex((q) => q.id === id)
    if (fromIndex === -1) return
    const clamped = Math.max(0, Math.min(toIndex, this.queue.length - 1))
    const [item] = this.queue.splice(fromIndex, 1)
    this.queue.splice(clamped, 0, item)
    this.emitQueue()
  }

  queueTogglePause(): void {
    this.queuePaused = !this.queuePaused
    this.emitQueue()
    if (!this.queuePaused) this.maybeDrainQueue()
  }

  queueClear(): void {
    this.queue = []
    this.emitQueue()
  }

  private maybeDrainQueue(): void {
    if (this.queuePaused || this.isStreaming || this.isChainInProgressRef.current) return
    const next = this.queue.shift()
    if (!next) return
    this.emitQueue()
    void this.executePrompt(next.content, next.attachments)
  }

  async emitByokStatus(): Promise<void> {
    const selected = selectedByokConnection()
    let summary = 'No BYOK provider selected. Using Freebuff cloud account.'
    try {
      const connections = await getCliByokStore().list()
      if (selected) {
        const current = connections.find((c) => c.id === selected.id)
        summary = current
          ? `Active BYOK: ${describeByokConnection(current)}`
          : `Active BYOK ID: ${selected.id}`
      } else if (connections.length > 0) {
        summary = `${connections.length} saved BYOK connection(s):\n${connections
          .map((c) => `- ${describeByokConnection(c)}`)
          .join('\n')}`
      }
    } catch (err) {
      summary = `Failed to read BYOK store: ${err instanceof Error ? err.message : String(err)}`
    }
    emitEvent('byok_updated', {
      ...(selected
        ? {
            selected: {
              id: selected.id,
              revision: selected.revision,
              provider: selected.provider,
              model: selected.model,
            },
          }
        : {}),
      summary,
    })
  }

  async runByokCommand(args: string): Promise<void> {
    await handleByokCommand(this.createRouterParams(`/byok ${args}`), args)
    await this.emitByokStatus()
  }

  async getReviewDiff(): Promise<void> {
    const cwd = tryGetProjectRoot() ?? process.cwd()
    let statusOut = ''
    let diffOut = ''
    try {
      const s = await execFileAsync('git', ['status', '--porcelain'], {
        cwd,
        maxBuffer: 2 * 1024 * 1024,
      })
      statusOut = s.stdout
      const d = await execFileAsync('git', ['diff', '--no-color'], {
        cwd,
        maxBuffer: 4 * 1024 * 1024,
      })
      diffOut = d.stdout
    } catch {
      emitEvent('review_diff', { files: [], raw_diff: '' })
      return
    }

    const fileStats = new Map<string, { additions: number; deletions: number }>()
    let currentFile: string | null = null
    for (const line of diffOut.split('\n')) {
      if (line.startsWith('diff --git ')) {
        const match = line.match(/ b\/(.+)$/)
        currentFile = match ? match[1] : null
        if (currentFile && !fileStats.has(currentFile)) {
          fileStats.set(currentFile, { additions: 0, deletions: 0 })
        }
      } else if (currentFile) {
        if (line.startsWith('+') && !line.startsWith('+++')) {
          fileStats.get(currentFile)!.additions += 1
        } else if (line.startsWith('-') && !line.startsWith('---')) {
          fileStats.get(currentFile)!.deletions += 1
        }
      }
    }

    const files = statusOut
      .split('\n')
      .map((l) => l.trimEnd())
      .filter(Boolean)
      .map((line) => {
        const status = line.slice(0, 2).trim() || '?'
        const filePath = line.slice(3).trim()
        const stats = fileStats.get(filePath) ?? { additions: 0, deletions: 0 }
        return {
          path: filePath,
          status,
          additions: stats.additions,
          deletions: stats.deletions,
        }
      })

    emitEvent('review_diff', { files, raw_diff: diffOut })
  }

  getDiagnostics(): void {
    const text = formatProcessDiagnostics(collectProcessDiagnostics())
    emitEvent('diagnostics', { text })
  }

  async adAction(action: string, target?: string): Promise<void> {
    if (action === 'deals') {
      await this.runSlashCommand('/deals')
    } else if (action === 'off') {
      await this.runSlashCommand('/deals off')
    } else if (action === 'use' && target) {
      await this.runSlashCommand(`/deals use ${target}`)
    }
  }

  async exportConversation(format: string, outPath?: string): Promise<void> {
    const messages = useChatStore.getState().messages
    const cwd = getProjectRoot()
    const ext = format === 'json' ? 'json' : 'md'
    const target = outPath
      ? path.resolve(cwd, outPath)
      : path.join(cwd, `freebuff-chat-${Date.now()}.${ext}`)
    const payload =
      ext === 'json'
        ? JSON.stringify(messages.map(serializeChatMessage), null, 2)
        : messages
            .map((m) => `## ${m.variant.toUpperCase()}\n\n${m.content}\n`)
            .join('\n---\n\n')
    fs.writeFileSync(target, payload, 'utf8')
    emitEvent('ui_signal', { toast: `Exported conversation to ${target}` })
  }

  dispose(): void {
    this.flushDeltas()
    flushLiveChatState()
    if (this.askUnsub) {
      this.askUnsub()
      this.askUnsub = null
    }
    for (const [id, pending] of this.pendingToolCalls) {
      pending.reject(new Error(`Bridge disposed before tool_response for ${id}`))
    }
    this.pendingToolCalls.clear()
    for (const unsub of this.unsubs) {
      try {
        unsub()
      } catch {}
    }
    this.unsubs = []
  }
}
