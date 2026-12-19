program RandomSource;

// The source of random numbers is `crypto.getRandomValues` (docs/design/wasm.md 4.5): the bytes
// asked for come, more than the 65536 bytes it fills at a time, and two draws differ.

uses System.SysUtils, Puy.Crypto;

function AllZero(const B: TBytes): Boolean;
begin
  Result := True;
  for var X in B do
    if X <> 0 then
      Exit(False);
end;

function Same(const A, B: TBytes): Boolean;
begin
  Result := Length(A) = Length(B);
  for var I := 0 to High(A) do
    if A[I] <> B[I] then
      Exit(False);
end;

begin
  var A := TCryptoRandom.Bytes(100000);
  var B := TCryptoRandom.Bytes(100000);
  WriteLn(Length(A), ' ', AllZero(A), ' ', Same(A, B));
  WriteLn(TGUID.NewGuid <> TGUID.NewGuid);
  Randomize;
  var N := Random(10);
  WriteLn((N >= 0) and (N < 10));
end.
