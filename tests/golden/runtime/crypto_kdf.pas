program CryptoKdf;

// TKeyDerivation of Puy.Crypto (docs/spec/stdlib/Puy.Crypto/README.md 4): the SHA-256 test
// cases of RFC 5869 (appendix A.1 to A.3) for HKDF, the PBKDF2-HMAC-SHA256 test vectors of
// RFC 7914 (section 11), the longest output of HKDF, and the arguments that raise
// EArgumentOutOfRangeException.
uses
  System.SysUtils, Puy.Crypto;

function Counting(First, Last: Byte): TBytes;
begin
  SetLength(Result, Last - First + 1);
  for var I := 0 to High(Result) do
    Result[I] := First + I;
end;

function Repeated(B: Byte; N: Integer): TBytes;
begin
  SetLength(Result, N);
  for var I := 0 to N - 1 do
    Result[I] := B;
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

procedure Check(const What: string; P: TProc);
begin
  try
    P();
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

var
  Empty: TBytes;

begin
  // RFC 5869 A.1: the basic case
  WriteLn('HKDF A.1: ', Hex(TKeyDerivation.Hkdf(THashAlgorithm.haSHA256, Counting($00, $0C),
    Repeated($0B, 22), Counting($F0, $F9), 42)));
  // A.2: longer inputs and output
  WriteLn('HKDF A.2: ', Hex(TKeyDerivation.Hkdf(THashAlgorithm.haSHA256, Counting($60, $AF),
    Counting($00, $4F), Counting($B0, $FF), 82)));
  // A.3: no salt and no info
  WriteLn('HKDF A.3: ', Hex(TKeyDerivation.Hkdf(THashAlgorithm.haSHA256, Empty,
    Repeated($0B, 22), Empty, 42)));

  // RFC 7914 section 11, with the password as a string (UTF-8) and as bytes
  WriteLn('PBKDF2 passwd: ', Hex(TKeyDerivation.Pbkdf2(THashAlgorithm.haSHA256, 'passwd',
    Utf8('salt'), 1, 64)));
  WriteLn('PBKDF2 Password: ', Hex(TKeyDerivation.Pbkdf2(THashAlgorithm.haSHA256,
    Utf8('Password'), Utf8('NaCl'), 80000, 64)));
  // A string password is its UTF-8 bytes
  WriteLn('PBKDF2 utf-8: ', Hex(TKeyDerivation.Pbkdf2(THashAlgorithm.haSHA512, 'パスワード',
    Utf8('salt'), 2, 16)) = Hex(TKeyDerivation.Pbkdf2(THashAlgorithm.haSHA512,
    Utf8('パスワード'), Utf8('salt'), 2, 16)));
  // A length of 0 is no bytes
  WriteLn('lengths 0: ', Length(TKeyDerivation.Hkdf(THashAlgorithm.haSHA256, Empty, Empty, Empty,
    0)), ' ', Length(TKeyDerivation.Pbkdf2(THashAlgorithm.haSHA256, 'p', Empty, 1, 0)));

  // HKDF gives up to 255 times the size of the hash
  WriteLn('HKDF longest: ', Length(TKeyDerivation.Hkdf(THashAlgorithm.haSHA256, Empty,
    Utf8('key'), Empty, 255 * 32)), ' ', Length(TKeyDerivation.Hkdf(THashAlgorithm.haSHA384,
    Empty, Utf8('key'), Empty, 255 * 48)), ' ', Length(TKeyDerivation.Hkdf(
    THashAlgorithm.haSHA512, Empty, Utf8('key'), Empty, 255 * 64)));
  Check('Hkdf(SHA-256, 8161)',
    procedure
    begin
      TKeyDerivation.Hkdf(THashAlgorithm.haSHA256, Empty, Utf8('key'), Empty, 255 * 32 + 1);
    end);
  Check('Hkdf(SHA-512, 16321)',
    procedure
    begin
      TKeyDerivation.Hkdf(THashAlgorithm.haSHA512, Empty, Utf8('key'), Empty, 255 * 64 + 1);
    end);
  Check('Hkdf(-1)',
    procedure
    begin
      TKeyDerivation.Hkdf(THashAlgorithm.haSHA256, Empty, Utf8('key'), Empty, -1);
    end);
  Check('Pbkdf2(Iterations 0)',
    procedure
    begin
      TKeyDerivation.Pbkdf2(THashAlgorithm.haSHA256, 'p', Utf8('salt'), 0, 32);
    end);
  Check('Pbkdf2(Iterations -1)',
    procedure
    begin
      TKeyDerivation.Pbkdf2(THashAlgorithm.haSHA256, Utf8('p'), Utf8('salt'), -1, 32);
    end);
  Check('Pbkdf2(Length -1)',
    procedure
    begin
      TKeyDerivation.Pbkdf2(THashAlgorithm.haSHA256, 'p', Utf8('salt'), 1, -1);
    end);
end.
