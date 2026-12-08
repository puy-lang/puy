// puy-test: random=1234567890123
program CryptoAead;

// TAead of Puy.Crypto (docs/spec/stdlib/Puy.Crypto/README.md 9): the layout and length of the
// sealed form, round trips with and without associated data, the failures of authentication,
// and wrong keys. The runner's source repeats the 8 bytes of the seed, so the nonce is fixed
// here and the sealed form is a known answer (checked against another implementation).
uses
  System.SysUtils, Puy.Crypto;

function Hex(const Bytes: TBytes): string;
begin
  Result := '';
  for var B in Bytes do
    Result := Result + IntToHex(B, 2).ToLower;
end;

function Utf8(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

function Counting(N: Integer): TBytes;
begin
  SetLength(Result, N);
  for var I := 0 to N - 1 do
    Result[I] := I;
end;

const
  PlainLengths: array[0..5] of Integer = (0, 1, 15, 16, 17, 100);
  KeyLengths: array[0..4] of Integer = (0, 16, 31, 33, 64);
  Names: array[TAeadAlgorithm] of string = ('AES-256-GCM', 'ChaCha20-Poly1305');

procedure Fails(const What: string; P: TProc);
begin
  try
    P();
    WriteLn('  ', What, ': no exception');
  except
    on E: ECryptoError do
      WriteLn('  ', What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Check(A: TAeadAlgorithm);
begin
  WriteLn(Names[A]);
  var Key := Counting(32);
  var Aead := TAead.Create(A, Key);

  // Known answers: nonce || ciphertext || tag
  WriteLn('  empty: ', Hex(Aead.Encrypt(nil)));
  WriteLn('  text with data: ', Hex(Aead.Encrypt(Utf8('hello'), Utf8('header'))));

  // Round trips and the length 12 + plaintext + 16
  for var N in PlainLengths do
  begin
    var Plain := Counting(N);
    var Sealed := Aead.Encrypt(Plain);
    var WithData := Aead.Encrypt(Plain, Utf8('id=42'));
    WriteLn('  ', N, ': length ', Length(Sealed), ', round trip ',
      Hex(Aead.Decrypt(Sealed)) = Hex(Plain), ', with data ',
      Hex(Aead.Decrypt(WithData, Utf8('id=42'))) = Hex(Plain));
  end;
  WriteLn('  empty data is no data: ', Length(Aead.Decrypt(Aead.Encrypt(Utf8('x')), nil)));

  var Sealed := Aead.Encrypt(Utf8('attack at dawn'), Utf8('to: bob'));
  WriteLn('  decrypted: ', TEncoding.UTF8.GetString(Aead.Decrypt(Sealed, Utf8('to: bob'))));
  var Positions: TArray<Integer> := [0, 11, 12, 25, High(Sealed)];
  for var I in Positions do
    Fails('byte ' + IntToStr(I) + ' changed',
      procedure
      begin
        var Changed := Copy(Sealed);
        Changed[I] := Changed[I] xor 1;
        Aead.Decrypt(Changed, Utf8('to: bob'));
      end);
  Fails('other key',
    procedure
    begin
      var Other := Copy(Key);
      Other[0] := 99;
      TAead.Create(A, Other).Decrypt(Sealed, Utf8('to: bob'));
    end);
  Fails('other data',
    procedure
    begin
      Aead.Decrypt(Sealed, Utf8('to: eve'));
    end);
  Fails('no data',
    procedure
    begin
      Aead.Decrypt(Sealed);
    end);
  Fails('truncated',
    procedure
    begin
      Aead.Decrypt(Copy(Sealed, 0, Length(Sealed) - 1), Utf8('to: bob'));
    end);
  Fails('appended',
    procedure
    begin
      var Longer := Copy(Sealed);
      SetLength(Longer, Length(Longer) + 1);
      Aead.Decrypt(Longer, Utf8('to: bob'));
    end);
  Fails('27 bytes',
    procedure
    begin
      Aead.Decrypt(Counting(27));
    end);
  Fails('empty',
    procedure
    begin
      Aead.Decrypt(nil);
    end);
  WriteLn('  generated key: ', Length(TAead.GenerateKey(A)));
end;

begin
  for var A := Low(TAeadAlgorithm) to High(TAeadAlgorithm) do
    Check(A);

  WriteLn('other algorithm');
  var Sealed := TAead.Create(TAeadAlgorithm.aaAes256Gcm, Counting(32)).Encrypt(Utf8('x'));
  Fails('ChaCha20-Poly1305 on AES-256-GCM',
    procedure
    begin
      TAead.Create(TAeadAlgorithm.aaChaCha20Poly1305, Counting(32)).Decrypt(Sealed);
    end);
  WriteLn('EAuthenticationError is an ECryptoError: ',
    EAuthenticationError.InheritsFrom(ECryptoError));

  WriteLn('keys');
  for var N in KeyLengths do
    try
      TAead.Create(TAeadAlgorithm.aaChaCha20Poly1305, Counting(N));
      WriteLn('  ', N, ': no exception');
    except
      on E: EArgumentException do
        WriteLn('  ', N, ': ', E.ClassName, ': ', E.Message);
    end;
end.
