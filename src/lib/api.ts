import { invoke } from '@tauri-apps/api/core'

export type Status = 'not_installed' | 'running' | 'stopped' | 'starting' | 'stopping' | 'unknown'

export interface Config {
  pc_name: string | null
  upload_dir: string
  http_port: number
  udp_port: number
  discover_message: string
}

export interface PanelState {
  setup: boolean
  uninstaller: boolean
  /** There is something to uninstall. */
  present: boolean
  status: Status
  /** May start and stop the service. */
  elevated: boolean
  /** May change settings. */
  can_edit: boolean
  config: Config
  config_error: string | null
  default_upload_dir: string
  ips: string[]
  install_dir: string
  version: string
}

export interface Received {
  time: string
  name: string
  device: string
  size: number
}

export type Operation =
  | 'install' | 'start' | 'stop' | 'restart'

export const getState = () => invoke<PanelState>('get_state')
export const getReceived = () => invoke<Received[]>('get_received')
export const readLog = (offset: number) =>
  invoke<{ text: string; offset: number; reset: boolean }>('read_log', { offset })
/** Resolves to false when the Windows permission prompt was declined. */
export const serviceAction = (operation: Operation) =>
  invoke<boolean>('service_action', { operation })
export const saveSettings = (config: Config) => invoke<boolean>('save_settings', { config })
export const pickFolder = (current: string) => invoke<string | null>('pick_folder', { current })
export const downloadsFolder = () => invoke<string | null>('downloads_folder')
export const openLocation = (which: 'uploads' | 'log' | 'logs') =>
  invoke<void>('open_location', { which })
export const openAsAdmin = () => invoke<boolean>('open_as_admin')
export const openUninstaller = () => invoke<void>('open_uninstaller')
export const uninstall = (keepData: boolean) =>
  invoke<'declined' | 'done' | 'folder_left'>('uninstall', { keepData })
export const quit = () => invoke<void>('quit')
export const finishSetup = () => invoke<void>('finish_setup')
