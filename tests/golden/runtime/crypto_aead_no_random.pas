// puy-test: no-random
program CryptoAeadNoRandom;

// Without a source of random numbers, TAead.Encrypt and TAead.GenerateKey raise
// ENotSupportedException (they need a nonce or a key), while Decrypt still works
// (docs/spec/stdlib/Puy.Crypto/README.md 9).
uses
  System.SysUtils, Puy.Crypto;

function Counting(N: Integer): TBytes;
begin
  SetLength(Result, N);
  for var I := 0 to N - 1 do
    Result[I] := I;
end;

function FromHex(const S: string): TBytes;
begin
  SetLength(Result, Length(S) div 2);
  for var I := 0 to High(Result) do
    Result[I] := StrToInt('$' + Copy(S, 2 * I + 1, 2));
end;

procedure Check(const What: string; P: TProc);
begin
  try
    P();
    WriteLn(What, ': no exception');
  except
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Aead := TAead.Create(TAeadAlgorithm.aaChaCha20Poly1305, Counting(32));
  Check('Encrypt',
    procedure
    begin
      Aead.Encrypt(Counting(4));
    end);
  Check('Encrypt with data',
    procedure
    begin
      Aead.Encrypt(Counting(4), Counting(2));
    end);
  Check('GenerateKey',
    procedure
    begin
      TAead.GenerateKey(TAeadAlgorithm.aaAes256Gcm);
    end);
  // "hello" with the associated data "header", sealed by crypto_aead with the same key
  var Sealed := FromHex('cb04fb711f010000cb04fb710eb48d79e7586958ec1110f6bdca18c0374048b3' +
    '0b');
  WriteLn('Decrypt: ', TEncoding.UTF8.GetString(Aead.Decrypt(Sealed, TEncoding.UTF8.GetBytes(
    'header'))));
end.
