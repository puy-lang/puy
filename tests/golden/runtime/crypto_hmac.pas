program CryptoHmac;

// THmac of Puy.Crypto (docs/spec/stdlib/Puy.Crypto/README.md 3): the seven test cases of
// RFC 4231 with SHA-256, SHA-384 and SHA-512 (case 5 is truncated to 128 bits), the same HMAC
// from data given in pieces, Verify, and the use of a THmac after Finish.
uses
  System.SysUtils, Puy.Crypto;

function Repeated(B: Byte; N: Integer): TBytes;
begin
  SetLength(Result, N);
  for var I := 0 to N - 1 do
    Result[I] := B;
end;

function Counting(First, Last: Byte): TBytes;
begin
  SetLength(Result, Last - First + 1);
  for var I := 0 to High(Result) do
    Result[I] := First + I;
end;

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

const
  Names: array[THashAlgorithm] of string = ('SHA-256', 'SHA-384', 'SHA-512');

procedure Vector(N: Integer; const Key, Data: TBytes; Truncate: Boolean = False);
begin
  for var A := Low(THashAlgorithm) to High(THashAlgorithm) do
  begin
    var Tag := THmac.Compute(A, Key, Data);
    if Truncate then
      Tag := Copy(Tag, 0, 16);
    WriteLn('case ', N, ' ', Names[A], ': ', Hex(Tag));
  end;
end;

begin
  Vector(1, Repeated($0B, 20), Utf8('Hi There'));
  Vector(2, Utf8('Jefe'), Utf8('what do ya want for nothing?'));
  Vector(3, Repeated($AA, 20), Repeated($DD, 50));
  Vector(4, Counting($01, $19), Repeated($CD, 50));
  Vector(5, Repeated($0C, 20), Utf8('Test With Truncation'), True);
  Vector(6, Repeated($AA, 131), Utf8('Test Using Larger Than Block-Size Key - Hash Key First'));
  Vector(7, Repeated($AA, 131), Utf8('This is a test using a larger than block-size key and a ' +
    'larger than block-size data. The key needs to be hashed before being used by the HMAC ' +
    'algorithm.'));

  // Data in pieces, as bytes and as strings (UTF-8), gives the HMAC of the whole
  var Key := Utf8('Jefe');
  var Whole := THmac.Compute(THashAlgorithm.haSHA512, Key, Utf8('what do ya want for nothing?'));
  var H := THmac.Create(THashAlgorithm.haSHA512, Key);
  H.Update(Utf8('what do '));
  H.Update('ya want ');
  H.Update(Repeated(0, 0));
  H.Update('for nothing?');
  WriteLn('pieces: ', Hex(H.Finish) = Hex(Whole));

  // A string is hashed as UTF-8
  var U := THmac.Create(THashAlgorithm.haSHA256, Key);
  U.Update('日本語');
  WriteLn('utf-8: ', Hex(U.Finish) = Hex(THmac.Compute(THashAlgorithm.haSHA256, Key,
    Utf8('日本語'))));

  // An unpaired surrogate is U+FFFD in UTF-8, as with TEncoding.UTF8
  var S := THmac.Create(THashAlgorithm.haSHA256, Key);
  S.Update('a' + #$D800);
  WriteLn('surrogate: ', Hex(S.Finish) = Hex(THmac.Compute(THashAlgorithm.haSHA256, Key,
    Utf8('a' + #$FFFD))));

  // Verify compares in constant time; a changed byte or another length is False
  var Data := Utf8('what do ya want for nothing?');
  var Tag := THmac.Compute(THashAlgorithm.haSHA256, Key, Data);
  WriteLn('verify: ', THmac.Verify(THashAlgorithm.haSHA256, Key, Data, Tag));
  var Bad := Copy(Tag);
  Bad[31] := Bad[31] xor 1;
  WriteLn('verify changed: ', THmac.Verify(THashAlgorithm.haSHA256, Key, Data, Bad));
  WriteLn('verify short: ', THmac.Verify(THashAlgorithm.haSHA256, Key, Data, Copy(Tag, 0, 16)));
  WriteLn('verify other key: ', THmac.Verify(THashAlgorithm.haSHA256, Utf8('jefe'), Data, Tag));
  WriteLn('verify other algorithm: ', THmac.Verify(THashAlgorithm.haSHA384, Key, Data, Tag));

  // After Finish, Update and Finish raise ECryptoError
  var F := THmac.Create(THashAlgorithm.haSHA256, Key);
  F.Update(Data);
  F.Finish;
  try
    F.Update(Data);
  except
    on E: ECryptoError do
      WriteLn('Update: ', E.ClassName, ': ', E.Message);
  end;
  try
    F.Update('text');
  except
    on E: ECryptoError do
      WriteLn('Update(string): ', E.ClassName, ': ', E.Message);
  end;
  try
    F.Finish;
  except
    on E: ECryptoError do
      WriteLn('Finish: ', E.ClassName, ': ', E.Message);
  end;
end.
