import type { ChatMessage, ContentBlock } from '../types/chat'
import type { PendingAttachment } from '../types/store'

export type RpcRequest = {
  id: string
  method: string
  params?: Record<string, any>
}

export type WireAttachment =
  | { kind: 'image'; path: string; filename: string; size?: number }
  | { kind: 'text'; id: string; content: string; preview: string; char_count: number }
  | {
      kind: 'file'
      id: string
      path: string
      filename: string
      is_directory: boolean
      content: string
      note?: string
    }

export type WireContentBlock =
  | {
      type: 'text'
      content: string
      text_type?: string
      status?: string
      is_collapsed?: boolean
      thinking_id?: string
    }
  | {
      type: 'tool'
      tool_call_id: string
      tool_name: string
      input: unknown
      output?: string
      agent_id?: string
      is_collapsed?: boolean
    }
  | {
      type: 'tool-input'
      input_id: string
      tool_name: string
      text: string
      agent_id?: string
    }
  | {
      type: 'agent'
      agent_id: string
      agent_name: string
      agent_type: string
      content: string
      status: string
      blocks: WireContentBlock[]
      initial_prompt?: string
      is_collapsed?: boolean
    }
  | {
      type: 'agent-list'
      id: string
      agents: Array<{ id: string; display_name: string }>
      agents_dir: string
      is_collapsed?: boolean
    }
  | { type: 'mode-divider'; mode: string }
  | { type: 'plan'; content: string }
  | {
      type: 'ask-user'
      tool_call_id: string
      questions: Array<{
        question: string
        header?: string
        options: Array<{ label: string; description?: string }>
        multi_select: boolean
      }>
      answers: Array<{
        question_index: number
        selected_option?: string
        selected_options?: string[]
        other_text?: string
      }>
      skipped: boolean
    }
  | {
      type: 'image'
      filename?: string
      media_type: string
      size?: number
      width?: number
      height?: number
      is_collapsed?: boolean
    }
  | {
      type: 'sponsored-proposal'
      target: string
      title?: string
      summary?: string
      state?: string
      answered: boolean
      busy: boolean
    }

export type WireChatMessage = {
  id: string
  variant: 'ai' | 'user' | 'agent' | 'error'
  content: string
  blocks: WireContentBlock[]
  timestamp: string
  parent_id?: string
  agent?: {
    agent_name: string
    agent_type: string
    response_count: number
    sub_agent_count?: number
  }
  is_completion: boolean
  is_complete: boolean
  credits?: number
  user_error?: string
  attachments: WireAttachment[]
  followups: Array<{ prompt: string; label?: string }>
}

function safeCloneJson(value: unknown, seen = new WeakSet<object>()): unknown {
  if (value === null || value === undefined) return value
  const t = typeof value
  if (t === 'string' || t === 'number' || t === 'boolean') return value
  if (t === 'bigint') return String(value)
  if (t === 'function' || t === 'symbol') return undefined
  if (t !== 'object') return String(value)
  const obj = value as object
  if (seen.has(obj)) return '[circular]'
  seen.add(obj)
  if (Array.isArray(obj)) {
    return obj.map((item) => safeCloneJson(item, seen))
  }
  const out: Record<string, unknown> = {}
  for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
    const cloned = safeCloneJson(v, seen)
    if (cloned !== undefined) out[k] = cloned
  }
  return out
}

export function serializeContentBlock(block: ContentBlock): WireContentBlock {
  switch (block.type) {
    case 'text':
      return {
        type: 'text',
        content: block.content ?? '',
        ...(block.textType ? { text_type: block.textType } : {}),
        ...(block.status ? { status: block.status } : {}),
        is_collapsed: Boolean(block.isCollapsed),
        ...(block.thinkingId ? { thinking_id: block.thinkingId } : {}),
      }
    case 'html':
      // Non-serializable React render blocks become safe plain-text notices.
      return {
        type: 'text',
        content: '[Interactive widget rendered by CLI]',
      }
    case 'tool':
      return {
        type: 'tool',
        tool_call_id: block.toolCallId,
        tool_name: String(block.toolName),
        input: safeCloneJson(block.input ?? {}),
        ...(block.output !== undefined ? { output: block.output } : {}),
        ...(block.agentId ? { agent_id: block.agentId } : {}),
        is_collapsed: Boolean(block.isCollapsed),
      }
    case 'tool-input':
      return {
        type: 'tool-input',
        input_id: block.inputId,
        tool_name: block.toolName,
        text: block.text,
        ...(block.agentId ? { agent_id: block.agentId } : {}),
      }
    case 'agent':
      return {
        type: 'agent',
        agent_id: block.agentId,
        agent_name: block.agentName,
        agent_type: block.agentType,
        content: block.content ?? '',
        status: block.status ?? 'running',
        blocks: (block.blocks ?? []).map(serializeContentBlock),
        ...(block.initialPrompt ? { initial_prompt: block.initialPrompt } : {}),
        is_collapsed: Boolean(block.isCollapsed),
      }
    case 'agent-list':
      return {
        type: 'agent-list',
        id: block.id,
        agents: block.agents.map((a) => ({ id: a.id, display_name: a.displayName })),
        agents_dir: block.agentsDir,
        is_collapsed: Boolean(block.isCollapsed),
      }
    case 'mode-divider':
      return { type: 'mode-divider', mode: block.mode }
    case 'plan':
      return { type: 'plan', content: block.content }
    case 'ask-user':
      return {
        type: 'ask-user',
        tool_call_id: block.toolCallId,
        questions: block.questions.map((q) => ({
          question: q.question,
          ...(q.header ? { header: q.header } : {}),
          options: q.options.map((o) => ({
            label: o.label,
            ...(o.description ? { description: o.description } : {}),
          })),
          multi_select: Boolean(q.multiSelect),
        })),
        answers: (block.answers ?? []).map((a) => ({
          question_index: a.questionIndex,
          ...(a.selectedOption !== undefined ? { selected_option: a.selectedOption } : {}),
          ...(a.selectedOptions !== undefined ? { selected_options: a.selectedOptions } : {}),
          ...(a.otherText !== undefined ? { other_text: a.otherText } : {}),
        })),
        skipped: Boolean(block.skipped),
      }
    case 'image':
      return {
        type: 'image',
        ...(block.filename ? { filename: block.filename } : {}),
        media_type: block.mediaType ?? 'image/png',
        ...(block.size !== undefined ? { size: block.size } : {}),
        ...(block.width !== undefined ? { width: block.width } : {}),
        ...(block.height !== undefined ? { height: block.height } : {}),
        is_collapsed: Boolean(block.isCollapsed),
      }
    case 'sponsored-proposal':
      return {
        type: 'sponsored-proposal',
        target: block.target,
        title: (block.proposal as { title?: string })?.title,
        summary: (block.proposal as { body?: string })?.body,
        state: (block.proposal as { state?: string })?.state,
        answered: Boolean(block.answered),
        busy: Boolean(block.busy),
      }
  }
}

export function serializeChatMessage(msg: ChatMessage): WireChatMessage {
  return {
    id: msg.id,
    variant: msg.variant,
    content: msg.content ?? '',
    blocks: (msg.blocks ?? []).map(serializeContentBlock),
    timestamp: msg.timestamp ?? new Date().toISOString(),
    ...(msg.parentId ? { parent_id: msg.parentId } : {}),
    ...(msg.agent
      ? {
          agent: {
            agent_name: msg.agent.agentName,
            agent_type: msg.agent.agentType,
            response_count: msg.agent.responseCount,
            ...(msg.agent.subAgentCount !== undefined
              ? { sub_agent_count: msg.agent.subAgentCount }
              : {}),
          },
        }
      : {}),
    is_completion: Boolean(msg.isCompletion),
    is_complete: Boolean(msg.isComplete),
    ...(msg.credits !== undefined ? { credits: msg.credits } : {}),
    ...(msg.userError ? { user_error: msg.userError } : {}),
    attachments: serializeAttachments((msg as { attachments?: PendingAttachment[] }).attachments),
    followups: Array.isArray((msg as { followups?: unknown[] }).followups)
      ? ((msg as { followups?: Array<{ prompt: string; label?: string }> }).followups ?? []).map(
          (f) => ({
            prompt: String(f.prompt ?? ''),
            ...(f.label ? { label: f.label } : {}),
          }),
        )
      : [],
  }
}

function serializeAttachments(list: PendingAttachment[] | undefined): WireAttachment[] {
  if (!Array.isArray(list)) return []
  return list.map((item) => {
    if (item.kind === 'image') {
      return {
        kind: 'image',
        path: item.path,
        filename: item.filename,
        ...(item.size !== undefined ? { size: item.size } : {}),
      }
    }
    if (item.kind === 'text') {
      return {
        kind: 'text',
        id: item.id,
        content: item.content,
        preview: item.preview,
        char_count: item.charCount,
      }
    }
    return {
      kind: 'file',
      id: item.id,
      path: item.path,
      filename: item.filename,
      is_directory: item.isDirectory,
      content: item.content,
      ...(item.note ? { note: item.note } : {}),
    }
  })
}

export function fromWireAttachments(list: WireAttachment[] | undefined): PendingAttachment[] {
  if (!Array.isArray(list)) return []
  return list.map((item) => {
    if (item.kind === 'image') {
      return {
        kind: 'image' as const,
        path: item.path,
        filename: item.filename,
        size: item.size,
        status: 'processing' as const,
      }
    }
    if (item.kind === 'text') {
      return {
        kind: 'text' as const,
        id: item.id,
        content: item.content,
        preview: item.preview,
        charCount: item.char_count,
      }
    }
    return {
      kind: 'file' as const,
      id: item.id,
      path: item.path,
      filename: item.filename,
      isDirectory: item.is_directory,
      content: item.content,
      status: 'ready' as const,
      note: item.note,
    }
  })
}
