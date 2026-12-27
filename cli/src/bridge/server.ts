#!/usr/bin/env bun
// stdio MUST be imported first so stdout is reserved strictly for NDJSON messages
// and common/src/env.ts defaults are populated before any workspace import.
import './stdio'
import '../pre-init/tree-sitter-wasm'

import { createInterface } from 'readline'

import { BridgeChatDriver } from './chat-driver'
import { type RpcRequest } from './protocol'
import { BridgeSessionDriver } from './session-driver'
import { emitEvent, emitResponse } from './stdio'

const sessionDriver = new BridgeSessionDriver()
const chatDriver = new BridgeChatDriver(sessionDriver)

let shuttingDown = false

async function shutdown(): Promise<void> {
  if (shuttingDown) return
  shuttingDown = true
  try {
    chatDriver.dispose()
    sessionDriver.dispose()
  } catch (err) {
    process.stderr.write(`[bridge] shutdown cleanup error: ${String(err)}\n`)
  }
  process.exit(0)
}

async function handleRequest(req: RpcRequest): Promise<void> {
  const { id, method, params } = req
  try {
    switch (method) {
      case 'initialize':
        await sessionDriver.init()
        await chatDriver.initialize({
          cwd: params?.cwd,
          continueChat: Boolean(params?.continue_chat),
          continueChatId: params?.continue_chat_id,
        })
        emitResponse(id, true, { initialized: true })
        return
      case 'select_project':
        await chatDriver.selectProject(String(params?.path ?? ''))
        emitResponse(id, true)
        return
      case 'start_login':
        void sessionDriver.startLogin()
        emitResponse(id, true)
        return
      case 'cancel_login':
        sessionDriver.cancelLogin()
        emitResponse(id, true)
        return
      case 'logout':
        await sessionDriver.logout()
        emitResponse(id, true)
        return
      case 'refresh_session':
        await sessionDriver.refreshSession()
        emitResponse(id, true)
        return
      case 'select_model':
        sessionDriver.selectModel(String(params?.model ?? ''))
        emitResponse(id, true)
        return
      case 'set_reasoning_effort':
        sessionDriver.setReasoningEffort(
          String(params?.model ?? ''),
          params?.effort ?? null,
        )
        emitResponse(id, true)
        return
      case 'confirm_admission':
        await sessionDriver.confirmAdmission()
        emitResponse(id, true)
        return
      case 'end_session':
        await sessionDriver.endSession()
        emitResponse(id, true)
        return
      case 'send_message':
        await chatDriver.sendMessage(
          String(params?.content ?? ''),
          params?.attachments,
        )
        emitResponse(id, true)
        return
      case 'run_slash_command':
        await chatDriver.runSlashCommand(String(params?.input ?? ''))
        emitResponse(id, true)
        return
      case 'run_bash':
        chatDriver.runBash(String(params?.command ?? ''))
        emitResponse(id, true)
        return
      case 'stop_run':
        chatDriver.stopRun()
        emitResponse(id, true)
        return
      case 'respond_ask_user':
        chatDriver.respondAskUser(
          String(params?.tool_call_id ?? ''),
          Array.isArray(params?.answers) ? params.answers : [],
          Boolean(params?.skipped),
        )
        emitResponse(id, true)
        return
      case 'list_history':
        chatDriver.listHistory()
        emitResponse(id, true)
        return
      case 'resume_chat':
        await chatDriver.resumeChat(String(params?.chat_id ?? ''))
        emitResponse(id, true)
        return
      case 'delete_chat':
        chatDriver.deleteChat(String(params?.chat_id ?? ''))
        emitResponse(id, true)
        return
      case 'new_chat':
        chatDriver.newChat()
        emitResponse(id, true)
        return
      case 'queue_add':
        chatDriver.queueAdd(String(params?.content ?? ''))
        emitResponse(id, true)
        return
      case 'queue_edit':
        chatDriver.queueEdit(String(params?.id ?? ''), String(params?.content ?? ''))
        emitResponse(id, true)
        return
      case 'queue_remove':
        chatDriver.queueRemove(String(params?.id ?? ''))
        emitResponse(id, true)
        return
      case 'queue_move':
        chatDriver.queueMove(
          String(params?.id ?? ''),
          Number(params?.to_index ?? 0),
        )
        emitResponse(id, true)
        return
      case 'queue_toggle_pause':
        chatDriver.queueTogglePause()
        emitResponse(id, true)
        return
      case 'queue_clear':
        chatDriver.queueClear()
        emitResponse(id, true)
        return
      case 'get_byok_status':
        await chatDriver.emitByokStatus()
        emitResponse(id, true)
        return
      case 'run_byok_command':
        await chatDriver.runByokCommand(String(params?.args ?? ''))
        emitResponse(id, true)
        return
      case 'get_review_diff':
        await chatDriver.getReviewDiff()
        emitResponse(id, true)
        return
      case 'get_diagnostics':
        chatDriver.getDiagnostics()
        emitResponse(id, true)
        return
      case 'ad_action':
        await chatDriver.adAction(String(params?.action ?? ''), params?.target)
        emitResponse(id, true)
        return
      case 'export_conversation':
        await chatDriver.exportConversation(
          String(params?.format ?? 'md'),
          params?.path,
        )
        emitResponse(id, true)
        return
      case 'tool_response':
        chatDriver.handleToolResponse(
          String(params?.id ?? ''),
          Boolean(params?.ok),
          params?.result,
          typeof params?.error === 'string' ? params.error : undefined,
        )
        emitResponse(id, true)
        return
      case 'shutdown':
        emitResponse(id, true, { bye: true })
        await shutdown()
        return
      default:
        emitResponse(id, false, undefined, `Unknown method: ${method}`)
    }
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err)
    emitResponse(id, false, undefined, message)
    emitEvent('error', { message })
  }
}

let pendingCount = 0
let stdinClosed = false

const rl = createInterface({
  input: process.stdin,
  crlfDelay: Infinity,
})

rl.on('line', (line) => {
  const trimmed = line.trim()
  if (!trimmed) return
  try {
    const req = JSON.parse(trimmed) as RpcRequest
    if (!req || typeof req.id !== 'string' || typeof req.method !== 'string') {
      emitEvent('error', { message: 'Invalid RPC request envelope' })
      return
    }
    pendingCount += 1
    void handleRequest(req).finally(() => {
      pendingCount -= 1
      if (stdinClosed && pendingCount === 0) {
        void shutdown()
      }
    })
  } catch (err) {
    emitEvent('error', {
      message: `Malformed JSON request: ${err instanceof Error ? err.message : String(err)}`,
    })
  }
})

rl.on('close', () => {
  stdinClosed = true
  if (pendingCount === 0) {
    void shutdown()
  }
})

process.on('SIGINT', () => void shutdown())
process.on('SIGTERM', () => void shutdown())
