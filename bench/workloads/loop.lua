-- P5 の比較：整数演算と分岐だけのループ（loop.pico と同じ計算）
function run(n)
  local s = 0
  for i = 0, n - 1 do
    s = (s + i * 7) % 1000003
    if (i & 3) == 0 then
      s = s + 1
    end
  end
  return s
end
