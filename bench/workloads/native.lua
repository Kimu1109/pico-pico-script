-- P5 の比較：ネイティブ関数の呼び出し（native.pico と同じ計算。bench_add は (a + b) & 0xFFFF を返す）
local bench_add = bench_add

function run(n)
  local s = 0
  for i = 0, n - 1 do
    s = bench_add(s, i)
  end
  return s
end
