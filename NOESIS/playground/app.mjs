const $ = id => document.getElementById(id);
const code = $("code"), args = $("args"), select = $("example");
const titles = {
  polynomial:"Polynomial sum", slope:"Value and derivative", squares:"Sum of squares",
  fib:"Fibonacci", transform:"Matrix powers", curve:"Polynomial evaluation",
  invariant:"Loop invariants", volume:"Determinant and trace", residual:"Squared error",
  growth:"Exact powers", stats:"Record state", pipeline:"Filter and pipe",
  short_circuit:"Short-circuit logic", count:"Count matches", grade:"Weighted score",
  ledger:"Running balance", model:"Linear transform"
};
const cn = {
  guide:"语法手册",title:"在线实验室",local:"代码在浏览器本地运行",opt:"自动优化",
  run:"运行",stop:"停止",reset:"重置",save:"下载 .ns ↓",input:"输入",output:"输出",
  ir:"指令",copy:"复制",copied:"已复制",steps:"执行步数",nodes:"节点",sums:"公式改写",
  quick:"语法速查",licenses:"许可声明",limits:"每个整数 4096 位 · 最多 100 万步 · 源码与输入合计 128 KiB",
  placeholder:"多个整数用空格分隔",running:"编译运行中…",ok:"运行成功",dirty:"已更改，请重新运行",
  fail:"运行出错",stopped:"已停止",timeout:"超过运行时限，请缩小输入或简化程序",
  custom:"按 Ctrl 或 ⌘ + Enter 运行。input() 按顺序读取输入栏里的整数。",
  discard:"放弃当前编辑并载入示例？",loading:"加载中…",empty:"无输出"
};
const en = {run:"Run",stop:"Stop",copied:"Copied",placeholder:"Space-separated integers",
  running:"Running…",ok:"Completed",dirty:"Edited · run to update",fail:"Error",stopped:"Stopped",
  timeout:"Time limit reached. Try smaller inputs or simplify the program.",
  custom:"Press Ctrl or ⌘ + Enter to run. Each input() reads the next integer from the input field.",
  discard:"Discard your edits and load the example?",loading:"Loading…",empty:"No output"};
const syntax = [
  ["out input() + 1","Read one integer and print its successor.","读取一个整数，输出它加一后的值。"],
  ["square(x) = x**2","Define a function before calling it.","先定义函数，再调用。"],
  ["out sum(i*i for i in 1..n)","Sum from 1 through n, including both ends. Define n first.","从 1 到 n 求平方和，包含两个端点。先给 n 赋值。"],
  ["out -7 // 3","Integer division rounds down to −3.","向下取整，得到 −3。"],
  ["out [1, 2] @ [3, 4]","Vector dot product, yielding 11.","向量点积，得到 11。"],
  ["out diff(square, 5)","With square defined above, output 25 and 10.","使用上面定义的 square，依次输出函数值 25 与导数 10。"]
];
document.querySelectorAll("[data-t]").forEach(el=>en[el.dataset.t]=el.textContent);
let zh = navigator.language.startsWith("zh"), examples, current, worker, timer;
let result, state="loading", listing=false, busy=false;
const t = key => (zh ? cn : en)[key];
const changed = () => examples && current && (code.value!==examples[current].code || args.value!==examples[current].args);
function translate(){
  document.documentElement.lang=zh?"zh-CN":"en";
  $("lang").textContent=zh?"English":"中文";
  document.querySelectorAll("[data-t]").forEach(el=>el.textContent=t(el.dataset.t));
  document.querySelectorAll(".guide").forEach(a=>a.href="https://github.com/FrTong-2/NOESIS/blob/main/NOESIS/docs/LANGUAGE"+(zh?".zh-CN":"")+".md");
  args.placeholder=t("placeholder");
  select.setAttribute("aria-label",zh?"选择示例":"Example");
  code.setAttribute("aria-label",zh?"NOESIS 源码":"NOESIS source");
  for(const op of select.options) op.textContent=zh?examples[op.value].title:titles[op.value];
  $("reference").replaceChildren();
  for(const [s,e,c] of syntax){
    const snippet=document.createElement("code"), note=document.createElement("span");
    snippet.textContent=s;note.textContent=zh?c:e;
    $("reference").append(snippet,note);
  }
  render();
}
function render(){
  $("run").disabled=!current;
  $("action").textContent=t(busy?"stop":"run");
  $("status").textContent=t(state);
  $("status").className=result?.error?"error":"";
  $("ir").disabled=!result?.graph;
  $("ir").setAttribute("aria-pressed",String(listing));
  $("out").setAttribute("aria-pressed",String(!listing));
  const value=$("value");
  value.className=result?.error?"error":listing?"listing":"";
  value.textContent=result?.error || (listing?result?.graph:result?.output) || (state==="ok"?t("empty"):"");
  $("copy").disabled=!value.textContent;
  for(const key of ["steps","nodes","sums"]) $(key).textContent=result?.[key]?.toLocaleString("en-US")??"—";
  if(!current)return;
  $("filename").textContent=current+".ns"+(changed()?" *":"");
  let hint=t("custom");
  if(!changed() && current==="polynomial"){
    hint=zh?"输入 1000 时，切换自动优化再运行。结果相同，执行步数分别为 34 和 13,007。":
      "With input 1000, toggle Optimize and run again. The result stays the same, but the step count switches between 34 and 13,007.";
  } else if(!changed() && zh) hint=examples[current].description;
  $("hint").textContent=hint;
}
function sync(){
  $("paint").scrollTop=$("lines").scrollTop=code.scrollTop;
  $("paint").scrollLeft=code.scrollLeft;
}
function highlight(){
  const src=code.value, paint=$("paint");
  $("lines").textContent=src.split("\n").map((_,i)=>i+1).join("\n");
  paint.replaceChildren();
  if(src.length>24000) paint.textContent=src;
  else {
    let i=0;
    for(const m of src.matchAll(/#[^\n]*|\b(?:out|for|in|if|else|and|or|not)\b|\b\d+\b|[a-zA-Z_]\w*(?=\()/g)){
      const s=document.createElement("span");
      s.textContent=m[0];
      s.className=m[0][0]==="#"?"comment":/^\d/.test(m[0])?"num":src[m.index+m[0].length]==="("?"fn":"kw";
      paint.append(src.slice(i,m.index),s);
      i=m.index+m[0].length;
    }
    paint.append(src.slice(i),"\n");
  }
  sync();
}
function cancel(next){
  clearTimeout(timer);
  worker?.terminate(); worker=null;busy=false;listing=false;result=null;state=next;render();
}
function run(){
  if(!current)return;
  if(busy){cancel("stopped");return;}
  busy=true;listing=false;state="running";result=null;render();
  const finish = data=>{
    clearTimeout(timer);
    busy=false;result=data;state=data.error?"fail":"ok";render();
  };
  try {
    worker??=new Worker("./worker.mjs",{type:"module"});
    const active=worker;
    worker.onmessage=e=>{if(active===worker)finish(e.data)};
    worker.onerror=e=>{if(active===worker){cancel("fail");finish({error:e.message||"Worker error"})}};
    worker.postMessage({code:code.value,args:args.value,optimize:$("opt").checked});
    timer=setTimeout(()=>cancel("timeout"),12000);
  }catch(err){finish({error:err.message});}
}
function load(name){
  if(changed() && !confirm(t("discard"))){select.value=current;return;}
  cancel("loading");
  current=select.value=name;
  code.value=examples[name].code;
  code.scrollTop=code.scrollLeft=0;
  args.value=examples[name].args;
  $("opt").checked=true;
  highlight();run();
}
function edit(){
  if(busy)cancel("dirty");
  else {result=null;listing=false;state="dirty";render();}
}
code.onscroll=sync;
code.oninput=()=>{highlight();edit()};
args.oninput=$("opt").onchange=edit;
$("run").onclick=run;
$("reset").onclick=()=>load(current);
$("lang").onclick=()=>{zh=!zh;translate()};
select.onchange=()=>load(select.value);
$("ir").onclick=()=>{listing=true;render()};
$("out").onclick=()=>{listing=false;render()};
$("copy").onclick=async()=>{
  try{await navigator.clipboard.writeText($("value").textContent);$("copy").textContent=t("copied");}
  catch{getSelection().selectAllChildren($("value"));}
  setTimeout(()=>$("copy").textContent=t("copy"),1300);
};
$("save").onclick=()=>{
  const a=document.createElement("a");
  a.href=URL.createObjectURL(new Blob([code.value],{type:"text/plain;charset=utf-8"}));
  a.download=(current||"program")+".ns";a.click();setTimeout(()=>URL.revokeObjectURL(a.href),1000);
};
document.addEventListener("keydown",e=>{
  if(e.key==="Enter"&&(e.metaKey||e.ctrlKey)){e.preventDefault();if(!busy)run();}
});
$("reset").disabled=code.disabled=args.disabled=true;
translate();
try {
  examples=await (await fetch("./examples.json")).json();
  for(const name of Object.keys(titles)) select.add(new Option(titles[name],name));
  $("reset").disabled=code.disabled=args.disabled=false;
  translate();
  const id=location.hash.slice(1);
  load(Object.hasOwn(titles,id)?id:"polynomial");
}catch(err){state="fail";result={error:err.message};render();}
