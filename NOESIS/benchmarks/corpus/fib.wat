(module (func (export "f") (param $x i32) (result i32)
  (local $a i32) (local $b i32) (local $t i32)
  i32.const 1 local.set $b
  block loop
    local.get $x i32.eqz br_if 1
    local.get $a local.get $b i32.add local.set $t
    local.get $b local.set $a
    local.get $t local.set $b
    local.get $x i32.const 1 i32.sub local.set $x br 0
  end end
  local.get $a i32.const 3 i32.add))
