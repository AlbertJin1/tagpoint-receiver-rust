import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'
import TrayMenu from './TrayMenu.svelte'

const tray = location.hash === '#tray-menu'
document.documentElement.classList.toggle('tray', tray)

export default mount(tray ? TrayMenu : App, { target: document.getElementById('app')! })
