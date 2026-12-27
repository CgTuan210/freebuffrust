// Must be imported BEFORE any @codebuff/* module so NDJSON stdout stays uncorrupted
// and common/src/env.ts validation passes in source checkouts without a .env file.
const rawStdoutWrite = process.stdout.write.bind(process.stdout)

function ensureDefaultEnv(key: string, value: string): void {
  if (!process.env[key]) {
    process.env[key] = value
  }
}

// Defaults align with public Freebuff production endpoints when unset.
ensureDefaultEnv('NEXT_PUBLIC_CB_ENVIRONMENT', 'prod')
ensureDefaultEnv('NEXT_PUBLIC_CODEBUFF_APP_URL', 'https://www.codebuff.com')
ensureDefaultEnv('NEXT_PUBLIC_FREEBUFF_APP_URL', 'https://freebuff.com')
ensureDefaultEnv('NEXT_PUBLIC_SUPPORT_EMAIL', 'support@codebuff.com')
ensureDefaultEnv('NEXT_PUBLIC_POSTHOG_API_KEY', 'disabled')
ensureDefaultEnv('NEXT_PUBLIC_POSTHOG_HOST_URL', 'https://app.posthog.com')
ensureDefaultEnv('NEXT_PUBLIC_STRIPE_PUBLISHABLE_KEY', 'pk_disabled')
ensureDefaultEnv('NEXT_PUBLIC_STRIPE_CUSTOMER_PORTAL', 'https://billing.stripe.com')
ensureDefaultEnv('NEXT_PUBLIC_WEB_PORT', '3000')

// Redirect all console output to stderr so stray logs never break NDJSON framing on stdout.
function writeStderr(args: unknown[]): void {
  try {
    const line =
      args
        .map((arg) => {
          if (typeof arg === 'string') return arg
          try {
            return JSON.stringify(arg)
          } catch {
            return String(arg)
          }
        })
        .join(' ') + '\n'
    process.stderr.write(line)
  } catch {
    // Ignore stderr write errors during shutdown.
  }
}

console.log = (...args: unknown[]) => writeStderr(args)
console.info = (...args: unknown[]) => writeStderr(args)
console.warn = (...args: unknown[]) => writeStderr(args)
console.debug = (...args: unknown[]) => writeStderr(args)

export function emitRaw(payload: unknown): void {
  try {
    const line = JSON.stringify(payload) + '\n'
    rawStdoutWrite(line)
  } catch (err) {
    process.stderr.write(`[bridge] failed to serialize stdout message: ${String(err)}\n`)
  }
}

export function emitResponse(
  id: string,
  ok: boolean,
  result?: unknown,
  error?: string,
): void {
  emitRaw({
    kind: 'response',
    id,
    ok,
    ...(result !== undefined ? { result } : {}),
    ...(error !== undefined ? { error } : {}),
  })
}

export function emitEvent(type: string, data?: unknown): void {
  emitRaw({
    kind: 'event',
    event: data !== undefined ? { type, data } : { type },
  })
}

export function emitToolRequest(
  id: string,
  toolName: string,
  input: unknown,
): void {
  emitRaw({
    kind: 'tool_request',
    id,
    tool_name: toolName,
    input: input ?? {},
  })
}
