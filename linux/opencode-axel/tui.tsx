// Local OpenCode 2.6 composer only. The terminal, other inputs and shell mode are out of scope.
import { Plugin } from '@opencode/plugin/tui'
import { createConnection } from 'node:net'
import { lstatSync } from 'node:fs'
import { isAbsolute, join } from 'node:path'

const word = /(?:^|\s)([a-zа-яёіїєґ]{2,32}[.,!?…]?)$/iu
const reply = /^[a-zа-яёіїєґ]+(?:[ ’'\-][a-zа-яёіїєґ]+){0,2}[.,!?…]?$/iu
function endpoint() {
  const dir = process.env.XDG_RUNTIME_DIR
  if (!dir || !isAbsolute(dir)) return
  const path = join(dir, 'axel-keys-prompt.sock')
  try {
    const user = process.getuid!(), root = lstatSync(dir), sock = lstatSync(path)
    if (root.uid === user && root.isDirectory() && sock.uid === user && sock.isSocket() && !((root.mode | sock.mode) & 0o077)) return path
  } catch { /* Axel Keys is off */ }
}

export default Plugin.define({
  id: 'axel.keys.local',
  setup(ctx) {
    return ctx.ui.slot({append:'prompt.footer', render(footer) {
      let anchor: any
      // Require the prompt's own footer and editor to be siblings in the known layout.
      // If a release changes the layout, leave the input alone.
      function editor() {
        if (footer.mode !== 'normal' || !anchor || anchor.isDestroyed || ctx.renderer.hasSelection) return
        const input:any = ctx.renderer.currentFocusedEditor
        if (!input || input.isDestroyed || !input.focused || input.hasSelection()) return
        const owner = anchor.parent?.parent
        if (!owner || input.parent?.parent?.parent !== owner || !input.extmarks?.getAll || input.extmarks.getAll().length) return
        return input
      }
      function check() {
        const input = editor()
        if (!input) return
        const path = endpoint()
        if (!path) return
        const text:string = input.plainText
        // One plain line, no command, path, code, credentials, markup or virtual attachment.
        if (text.length>2048 || input.cursorOffset!==text.length || /[^a-zа-яёіїєґ0-9 ,.!?…—–\-]/iu.test(text) ||
            /^(?:[ !.\-]*)(?:!|sudo\b|git\b|npm\b|cargo\b|ssh\b|curl\b|python\b|bash\b|sh\b)/iu.test(text) ||
            /(?:^|\s)(?:парол\S*|password|token|токен|secret|api key)\s/iu.test(text)) return
        const typed = word.exec(text)?.[1]
        if (!typed || /[a-zа-яё][A-ZА-ЯЁ]/u.test(typed)) return
        const end=text.length+1
        const socket=createConnection(path)
        socket.on('error',()=>socket.destroy())
        socket.setTimeout(160,()=>socket.destroy())
        socket.once('connect',()=>socket.write(typed+'\n'))
        let data=''
        socket.setEncoding('utf8')
        socket.on('data',chunk=>{
          data+=chunk
          if (!data.includes('\n') && data.length<50) return
          const fixed=data.slice(0,-1)
          try {
            if (data.endsWith('\n') && fixed.length<=48 && reply.test(fixed) && editor()===input &&
                input.cursorOffset===end && input.plainText===text+' ') {
              input.setSelection(end-typed.length-1,end)
              input.insertText(fixed+' ')
              if (input.plainText===text.slice(0,-typed.length)+fixed+' ') socket.write('ok\n')
            }
          } catch { /* prompt disposed before the response */ } finally {socket.end()}
        })
      }
      ctx.keymap.layer(()=>({priority:5,enabled:()=>footer.mode==='normal',commands:[{bind:'space',run:(_,event)=>{
        // OpenCode 2.6.7 can omit the event for an anonymous binding.
        if (!event || (!event.shift && !event.ctrl && !event.meta && !(event as any).alt)) {
          try { check() } catch { /* preserve native dispatch */ }
        }
        return false
      }}]}))
      return <box height={0} width={0} position="absolute" ref={(box:any)=>{anchor=box}} />
    }})
  }
})
