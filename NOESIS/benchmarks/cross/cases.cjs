const fs = require("node:fs");

// All intermediate integers in the measured domains fit Number exactly.
function polynomial(n) {
  let total = 0;
  for (let i = 1; i <= n; i++) total += i*i*i + 3*i*i + 2*i;
  return total;
}
function formula(n) {
  return n*(n+1)*(n+2)*(n+3)/4;
}
function fib(n) {
  let a = 0, b = 1;
  for (let i = 0; i < n; i++) {
    const next = a + b;
    a = b;
    b = next;
  }
  return a;
}
const compute = {polynomial, formula, fib}[process.argv[2]];
const text = fs.readFileSync(0, "ascii").trim();
if (text) process.stdout.write(text.split("\n").map(n => compute(Number(n))).join("\n") + "\n");
