export function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(bytes < 10240 ? 1 : 0)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}

const clock = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' })
const day = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' })

export const isToday = (iso: string) => new Date(iso).toDateString() === new Date().toDateString()

export function when(iso: string): string {
  const date = new Date(iso)
  return isToday(iso) ? clock.format(date) : `${day.format(date)}, ${clock.format(date)}`
}

export interface LogLine {
  id: number
  time: string
  tag: string
  message: string
}

const PATTERN = /^(?:(\d{4}-\d\d-\d\d) )?(\d{1,2}:\d\d:\d\d [AP]M)\s+\[(\w+)\]\s+(.*)$/
let nextId = 0

/** Also reads lines from the C# version, which had no date. */
export function parseLog(text: string): LogLine[] {
  return text
    .split(/\r?\n/)
    .filter((line) => line.trim())
    .map((line) => {
      const m = PATTERN.exec(line)
      if (!m) return { id: nextId++, time: '', tag: '', message: line }
      const today = m[1] && isToday(`${m[1]}T00:00:00`)
      const date = m[1] && !today ? `${day.format(new Date(`${m[1]}T00:00:00`))}, ` : ''
      return { id: nextId++, time: date + m[2], tag: m[3], message: m[4] }
    })
}
