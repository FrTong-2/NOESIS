const encoder = new TextEncoder();
const decoder = new TextDecoder();

export function execute(module, source, args, optimize) {
  const code = encoder.encode(source);
  const inputs = encoder.encode(args);
  if (code.length + inputs.length > 131072) throw Error("Source and inputs exceed 128 KiB.");
  const vm = new WebAssembly.Instance(module).exports;
  const start = vm.ns_alloc(code.length + inputs.length);
  const buffer = new Uint8Array(vm.memory.buffer);
  buffer.set(code, start);
  buffer.set(inputs, start + code.length);
  const length = vm.ns_run(code.length, Number(optimize));
  const text = decoder.decode(new Uint8Array(vm.memory.buffer, vm.ns_data(), length));
  const split = text.indexOf("\n");
  if (text.startsWith("error\n")) throw Error(text.slice(split + 1));
  const [steps, nodes, sums, hoisted, shared] = text.slice(0, split).split(" ").map(Number);
  const [output, graph] = text.slice(split + 1).split("\0");
  return {steps, nodes, sums, hoisted, shared, output, graph};
}
