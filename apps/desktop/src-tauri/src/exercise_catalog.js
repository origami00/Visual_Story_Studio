// Executed only by a matching isolated Development exercise. Never accepts
// a script, action, project or path from a caller. All checks use the real UI.
(() => {
  if (!/^https?:\/\/tauri\.localhost(?:\/|$)/.test(location.href) || self !== top) return null
  const key = Symbol.for("vss.development.catalog.probe")
  if (window[key]) return window[key]
  const state = window[key] = {stage:"library"}
  const visible = element => !!element?.getClientRects().length && getComputedStyle(element).visibility === 'visible'
  const text = (root, selector, value) => [...root.querySelectorAll(selector)]
    .find(node => node.textContent.trim() === value && visible(node))
  const until = async predicate => {
    for (let tries = 0; tries < 300; tries++) {
      const result = predicate()
      if (result) return result
      await new Promise(resolve => setTimeout(resolve, 100))
    }
    throw Error()
  }
  const fail = () => { state.failed = true }
  addEventListener('error', fail)
  addEventListener('unhandledrejection', fail)
  void (async () => {
    const center = await until(() => {
      const home = document.querySelector('main.library')
      if (!home || !text(home,'h2','本机项目') || !text(home,'strong','还没有本机项目')) return
      const create = home.querySelector('button.launch.highlight')
      if (!visible(create) || create.disabled || !create.textContent.startsWith('新建项目')) return
      return text(home,'button.launch:enabled','本机项目中心')
    })
    state.stage = 'images'
    await Promise.all(Array.from(document.images, image => image.decode()))
    state.stage = 'recents'
    const recents = await window.__TAURI_INTERNALS__.invoke('list_projects')
    if (!Array.isArray(recents) || recents.length !== 0) throw Error()
    state.listProjects = recents.length
    state.stage = 'center'
    center.click()
    const dialog = await until(() => {
      const panel = document.querySelector('dialog[open][aria-label="本机项目中心"]')
      if (visible(panel) && text(panel,'span','0 个项目') && panel.innerText.includes('没有可显示的本机项目。')) return panel
    })
    state.stage = 'catalog'
    const result = await window.__TAURI_INTERNALS__.invoke('list_registered_projects')
    if (!Array.isArray(result.projects) || result.projects.length !== 0 || result.invalidCount !== 0) throw Error()
    state.registeredProjects = result.projects.length
    state.invalidRegistrations = result.invalidCount
    state.stage = 'close'
    const close = dialog.querySelector('button[aria-label="关闭项目中心"]:enabled')
    if (!visible(close)) throw Error()
    close.click()
    await until(() => !visible(dialog) && visible(center))
    state.width = innerWidth
    state.height = innerHeight
    state.scale = devicePixelRatio
    state.agent = navigator.userAgent.match(/Edg\/[0-9.]+/)?.[0] || navigator.userAgent.match(/Chrome\/[0-9.]+/)?.[0]
    state.stage = 'complete'
  })().catch(fail)
  return state
})()
