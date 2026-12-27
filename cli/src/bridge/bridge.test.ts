import { describe, expect, test } from 'bun:test'
import * as fs from 'fs'
import * as os from 'os'
import * as path from 'path'

type WireMessage =
  | { kind: 'response'; id: string; ok: boolean; result?: any; error?: string }
  | { kind: 'event'; event: { type: string; data?: any } }

function createBridgeClient(projectDir: string, configDir: string) {
  const cliDir = path.resolve(import.meta.dir, '../..')
  const serverPath = path.resolve(import.meta.dir, 'server.ts')
  const proc = Bun.spawn(['bun', 'run', serverPath], {
    stdin: 'pipe',
    stdout: 'pipe',
    stderr: 'pipe',
    env: {
      ...process.env,
      CODEBUFF_CONFIG_DIR: configDir,
      XDG_CONFIG_HOME: configDir,
      HOME: configDir,
    },
    cwd: cliDir,
  })

  const messages: WireMessage[] = []
  const waiters: Array<() => void> = []
  let rawLines = 0
  let stdoutBuffer = ''
  let stderrText = ''
  let exited = false
  let exitCode: number | null = null
  const decoder = new TextDecoder()

  const stderrPromise = (async () => {
    const reader = proc.stderr.getReader()
    try {
      while (true) {
        const { done, value } = await reader.read()
        if (done) break
        stderrText += decoder.decode(value, { stream: true })
      }
    } finally {
      reader.releaseLock()
    }
  })()

  void proc.exited.then((code) => {
    exited = true
    exitCode = code
    const pending = waiters.splice(0)
    for (const w of pending) w()
  })

  const readerPromise = (async () => {
    const reader = proc.stdout.getReader()
    try {
      while (true) {
        const { done, value } = await reader.read()
        if (done) break
        stdoutBuffer += decoder.decode(value, { stream: true })
        let idx: number
        while ((idx = stdoutBuffer.indexOf('\n')) !== -1) {
          const line = stdoutBuffer.slice(0, idx).trim()
          stdoutBuffer = stdoutBuffer.slice(idx + 1)
          if (!line) continue
          rawLines += 1
          const parsed = JSON.parse(line) as WireMessage
          messages.push(parsed)
          const pending = waiters.splice(0)
          for (const w of pending) w()
        }
      }
    } finally {
      reader.releaseLock()
    }
  })()

  let seq = 0
  async function waitFor<T>(
    predicate: () => T | undefined,
    timeoutMs = 15_000,
    label = 'condition',
  ): Promise<T> {
    const existing = predicate()
    if (existing !== undefined) return existing
    const deadline = Date.now() + timeoutMs
    while (Date.now() < deadline) {
      if (exited) {
        await stderrPromise.catch(() => {})
        throw new Error(`Bridge exited early (code=${exitCode}) waiting for ${label}. stderr:\n${stderrText}`)
      }
      await new Promise<void>((resolve) => {
        const t = setTimeout(resolve, 100)
        waiters.push(() => {
          clearTimeout(t)
          resolve()
        })
      })
      const hit = predicate()
      if (hit !== undefined) return hit
    }
    throw new Error(`Timed out waiting for ${label}. stderr:\n${stderrText}`)
  }

  async function request(method: string, params?: Record<string, unknown>) {
    seq += 1
    const id = `req-${seq}`
    const line = JSON.stringify({ id, method, ...(params ? { params } : {}) }) + '\n'
    proc.stdin.write(line)
    return waitFor(
      () =>
        messages.find(
          (m): m is Extract<WireMessage, { kind: 'response' }> =>
            m.kind === 'response' && m.id === id,
        ),
      15_000,
      `response for ${method}`,
    )
  }

  function eventsOf(type: string) {
    return messages
      .filter((m): m is Extract<WireMessage, { kind: 'event' }> => m.kind === 'event')
      .filter((m) => m.event.type === type)
      .map((m) => m.event.data)
  }

  async function close() {
    try {
      await request('shutdown')
    } catch {}
    await proc.exited
    await readerPromise
  }

  return { request, waitFor, eventsOf, close, getRawLines: () => rawLines }
}

describe('headless bridge server', () => {
  test('initializes cleanly, runs slash/queue/bash/diff/diagnostics commands, and keeps stdout pure NDJSON', async () => {
    const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'freebuff-bridge-test-'))
    const projectDir = path.join(tmpRoot, 'proj')
    const configDir = path.join(tmpRoot, 'cfg')
    fs.mkdirSync(projectDir, { recursive: true })
    fs.mkdirSync(configDir, { recursive: true })

    const bridge = createBridgeClient(projectDir, configDir)
    try {
      const initRes = await bridge.request('initialize', { cwd: projectDir })
      expect(initRes.ok).toBe(true)

      const ready = await bridge.waitFor(() => bridge.eventsOf('ready')[0], 10_000, 'ready')
      expect(ready.cwd).toBe(projectDir)
      expect(ready.slash_commands.length).toBeGreaterThanOrEqual(24)

      const diagRes = await bridge.request('get_diagnostics')
      expect(diagRes.ok).toBe(true)
      const diag = await bridge.waitFor(() => bridge.eventsOf('diagnostics')[0], 5_000, 'diagnostics')
      expect(diag.text).toContain('process diagnostics')

      const queueAdd1 = await bridge.request('queue_add', { content: 'first task' })
      expect(queueAdd1.ok).toBe(true)
      const queueAdd2 = await bridge.request('queue_add', { content: 'second task' })
      expect(queueAdd2.ok).toBe(true)

      const latestQueue = await bridge.waitFor(() => {
        const list = bridge.eventsOf('queue_updated')
        return list.find((q) => q.items.length === 2)
      }, 5_000, 'queue_updated len 2')

      const secondId = latestQueue.items[1].id
      await bridge.request('queue_edit', { id: secondId, content: 'second edited' })
      await bridge.request('queue_move', { id: secondId, to_index: 0 })
      const afterMove = await bridge.waitFor(() => {
        const list = bridge.eventsOf('queue_updated')
        return list.find((q) => q.items[0]?.content === 'second edited')
      }, 5_000, 'queue move')
      expect(afterMove.items[0].id).toBe(secondId)
      await bridge.request('queue_remove', { id: secondId })
      await bridge.request('queue_clear')

      const bashRes = await bridge.request('run_bash', { command: 'echo freebuff-bridge-ok' })
      expect(bashRes.ok).toBe(true)
      const bashDone = await bridge.waitFor(() => {
        const upserts = bridge.eventsOf('block_upserted')
        return upserts.find(
          (u) => u.block?.type === 'tool' && String(u.block.output ?? '').includes('freebuff-bridge-ok'),
        )
      }, 10_000, 'bash output block')
      expect(bashDone.block.tool_name).toBe('run_terminal_command')

      const helpRes = await bridge.request('run_slash_command', { input: '/help' })
      expect(helpRes.ok).toBe(true)
      const queueSlash = await bridge.request('run_slash_command', { input: '/queue' })
      expect(queueSlash.ok).toBe(true)
      const todoSlash = await bridge.request('run_slash_command', { input: '/todo' })
      expect(todoSlash.ok).toBe(true)
      const newSlash = await bridge.request('run_slash_command', { input: '/new' })
      expect(newSlash.ok).toBe(true)

      const diffRes = await bridge.request('get_review_diff')
      expect(diffRes.ok).toBe(true)
      await bridge.waitFor(() => bridge.eventsOf('review_diff')[0], 5_000, 'review_diff')

      const histRes = await bridge.request('list_history')
      expect(histRes.ok).toBe(true)
      await bridge.waitFor(() => bridge.eventsOf('history_list')[0], 5_000, 'history_list')

      expect(bridge.getRawLines()).toBeGreaterThan(10)
    } finally {
      await bridge.close()
      fs.rmSync(tmpRoot, { recursive: true, force: true })
    }
  }, 30_000)
})
