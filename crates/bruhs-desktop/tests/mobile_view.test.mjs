// Run with node --test crates/bruhs-desktop/tests/mobile_view.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../../bruhs-core/src/mobile/web/mobile.js", import.meta.url), "utf8");
const body = (from, to) => source.slice(source.indexOf(from), source.indexOf(to));

test("a refresh hint on a live thread cannot block navigation", async () => {
  const state = {
    token: "fixture", stopped: false, generation: 1, view: {kind:"thread"},
    liveView: {}, pendingCommand: null, refreshTask: null, refreshAgain: false,
    online: true, controls() {}, api: async () => ({value:"directory"}),
    renderThreads(value) { assert.equal(value, "directory"); state.loaded = true; },
  };
  runInNewContext(body("function requestRefresh()", "async function syncSession()"), state);
  state.requestRefresh();
  await state.refreshTask;
  state.liveView=null;
  state.generation++;
  state.view={kind:"threads"};
  state.requestRefresh();
  await state.refreshTask;
  assert.equal(state.loaded,true);
});

test("an uncertain terminal key is never replayed or written to the outbox", async () => {
  const input = {value:"unsent"}, status = {}, sent = [];
  let reconciled = 0;
  const state = {
    token:"fixture", sending:false, online:true, pendingCommand:null,
    document:{querySelector:id => id==="#terminal-input" ? input : status},
    scopes:()=>["terminal_input"], controls(){}, viewBytes:new TextEncoder(),
    command:action => ({id:"test", sequence:1, action}),
    api:async (_,opts)=>{sent.push(JSON.parse(opts.body));throw Error("lost response");},
    syncSession:async ()=>{reconciled++;},
  };
  runInNewContext(body("let terminalSession =", "function renderView("), state);
  state.setTerminalSession("first");
  assert.equal(input.value,"");
  await state.sendKey({text:"bad\r"});
  await state.sendKey({text:"☕".repeat(1500)});
  assert.equal(sent.length,0);
  input.value="transient";
  await state.sendKey({text:input.value});
  assert.equal(input.value,"");
  assert.equal(reconciled,1);
  assert.match(status.textContent,/Delivery uncertain/);
  input.value="old tab";
  state.setTerminalSession(null);
  await state.sendKey("enter");
  assert.equal(input.value,"");
  assert.deepEqual(sent.map(c=>c.action),[{kind:"terminal_input",session:"first",input:{text:"transient"}}]);
});

test("a dropped foreground stream resumes the last verified view once", async () => {
  const cursors=[];
  const encoder=new TextEncoder();
  const current={thread:{id:"thread"},title:"current ☕"};
  const text=JSON.stringify(current);
  const id=Buffer.from(await crypto.subtle.digest("SHA-256",encoder.encode(text))).toString("hex");
  let finish;
  const done=new Promise(resolve=>{finish=resolve;});
  const state={
    AbortController, crypto, TextEncoder, TextDecoder, URLSearchParams, setTimeout, clearTimeout,
    document:{hidden:false}, generation:1,stopped:false, token:"fixture", online:true,
    controls(){}, renderThread(){}, requestRefresh:finish,
    fetch:async (_,options)=>{
      cursors.push(options.headers["x-bruhs-view"]);
      const frame=cursors.length===1 ? {kind:"reset",text,id} : {kind:"current",id};
      return new Response("event: bruhs-view-v1\ndata: "+JSON.stringify(frame)+"\n\n",
        {headers:{"content-type":"text/event-stream"}});
    },
  };
  runInNewContext(body("let liveView =", 'document.addEventListener("visibilitychange",()=>{closeView'), state);
  await state.watchView({kind:"thread",id:"thread"},1);
  await done;
  assert.deepEqual(cursors,["",id]);
});

test("terminal text cannot be entered before the host identifies the session", () => {
  const elements=[];
  const el=()=>{const node={dataset:{},setAttribute(){},append(){}};elements.push(node);return node;};
  const state={
    app:{append(){}},el,button:el,online:true,sending:false,pendingCommand:null,
    stopped:false,token:"fixture",connection:{},disconnect:{},scopes:()=>["terminal_input"],
    document:{
      querySelector:selector=>elements.find(n=>"#"+n.id===selector),
      querySelectorAll:selector=>selector==="[data-mutation]" ? elements.filter(n=>n.dataset.mutation) : [],
    },
  };
  runInNewContext(body("function controls()", "function notice(")+body("let terminalSession =", "function renderView("),state);
  state.terminalControls();
  state.controls();
  const field=state.document.querySelector("#terminal-input");
  assert.equal(field.disabled,true);
  state.setTerminalSession("ready");
  assert.equal(field.disabled,false);
  state.setTerminalSession(null);
  assert.equal(field.disabled,true);
});
