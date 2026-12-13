import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { fileURLToPath } from 'node:url'

const helper = fileURLToPath(new URL('./cli-inspect-consent.ps1', import.meta.url))

// Never point this helper at an ordinary developer profile. Both programs
// authenticate the exact isolated fixture process before touching its dialog.
export async function exchangeCli(ctx, command, prompts=[], {excluded=[]}={}) {
  const cli=spawn(ctx.exe,['--cli','--exercise='+ctx.evidence.exercise],{
    cwd:ctx.root,stdio:['pipe','pipe','pipe'],windowsHide:true,timeout:120000,
  })
  let stdout='',stderr=''
  cli.stdout.setEncoding('utf8').on('data',text=>{stdout+=text})
  cli.stderr.setEncoding('utf8').on('data',text=>{stderr+=text})
  const finished=once(cli,'close')
  cli.stdin.end(JSON.stringify({schemaVersion:1,environmentId:'development',command}))
  try {
    async function scopedDialog(prompt,choice) {
      const proof=spawn('powershell.exe',[
        '-NoProfile','-NonInteractive','-File',helper,'-AppPid',String(cli.pid),'-ParentPid',String(process.pid),
        '-Exercise',ctx.evidence.exercise,'-ProjectId',prompt.projectId??command.projectId,
        '-Exe',ctx.exe,'-Choice',choice,
        ...(prompt.workId?['-WorkId',prompt.workId]:[]),
        ...(prompt.nodeId?['-NodeId',prompt.nodeId]:[]),
        ...(prompt.docId?['-DocumentId',prompt.docId]:[]),
        ...(prompt.text?['-Expected',prompt.text]:[]),
        ...(prompt.fingerprint?['-Fingerprint',prompt.fingerprint]:[]),
      ],{stdio:['ignore','pipe','pipe'],windowsHide:true,timeout:42000})
      let output='',errors=''
      proof.stdout.setEncoding('utf8').on('data',part=>{output+=part})
      proof.stderr.setEncoding('utf8').on('data',part=>{errors+=part})
      const [code]=await once(proof,'close')
      assert.equal(code,0,errors)
      assert.match(output,new RegExp('^CONSENT '+cli.pid+' [1-9][0-9]* '+choice+'\\r?\\n$','u'))
    }
    for(const prompt of prompts) {
      if(prompt.beforeChoice) {
        await scopedDialog(prompt,'observe')
        await prompt.beforeChoice()
      }
      await scopedDialog(prompt,prompt.choice??'approve')
    }
  } catch(error) {
    if(cli.exitCode===null) cli.kill()
    await finished
    throw error
  }
  const [code,signal]=await finished
  assert.equal(signal,null)
  assert.equal(stderr,'')
  assert.match(stdout,/^\{[^\r\n]*\}\r?\n$/u)
  assert.ok(Buffer.byteLength(stdout)<=96*1024)
  for(const value of [ctx.location,...excluded]) {
    assert.ok(!stdout.includes(JSON.stringify(value).slice(1,-1)))
  }
  return {code,body:JSON.parse(stdout)}
}
