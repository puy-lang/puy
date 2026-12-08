program HashHmac;

// HMAC test vectors: RFC 2202 (MD5, SHA-1) and RFC 4231 (SHA-2), with a short key and a key
// longer than the block (hashed first). SHA-512/256 has no published vectors; its values come
// from another HMAC implementation.
uses
  System.SysUtils, System.Hash;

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

const
  Data2 = 'what do ya want for nothing?';
  Data6 = 'Test Using Larger Than Block-Size Key - Hash Key First';
  Data4231 = 'Test Using Large' + 'r Than Block-Siz' + 'e Key - Hash Key' + ' First';

begin
  // Test case 2: the key "Jefe"
  WriteLn('HMAC-MD5 2: ', THashMD5.GetHMAC(Data2, 'Jefe'));
  WriteLn('HMAC-SHA-1 2: ', THashSHA1.GetHMAC(Data2, 'Jefe'));
  WriteLn('HMAC-SHA-256 2: ', THashSHA2.GetHMAC(Data2, 'Jefe'));
  WriteLn('HMAC-SHA-384 2: ', THashSHA2.GetHMAC(Data2, 'Jefe', TSHA2Version.SHA384));
  WriteLn('HMAC-SHA-512 2: ', THashSHA2.GetHMAC(Data2, 'Jefe', TSHA2Version.SHA512));
  WriteLn('HMAC-SHA-512/256 2: ', THashSHA2.GetHMAC(Data2, 'Jefe', TSHA2Version.SHA512_256));

  // RFC 2202 test case 6: an 80-byte key, longer than the 64-byte block
  var Key80 := Repeated($AA, 80);
  var D6 := TEncoding.UTF8.GetBytes(Data6);
  WriteLn('HMAC-MD5 6: ', Hex(THashMD5.GetHMACAsBytes(D6, Key80)));
  WriteLn('HMAC-SHA-1 6: ', Hex(THashSHA1.GetHMACAsBytes(D6, Key80)));

  // RFC 4231 test case 6: a 131-byte key, longer than the 128-byte block of SHA-384/512
  var Key131 := Repeated($AA, 131);
  var D4231 := TEncoding.UTF8.GetBytes(Data4231);
  WriteLn('HMAC-SHA-256 6: ', Hex(THashSHA2.GetHMACAsBytes(D4231, Key131)));
  WriteLn('HMAC-SHA-512 6: ',
    Hex(THashSHA2.GetHMACAsBytes(D4231, Key131, TSHA2Version.SHA512)));
  WriteLn('HMAC-SHA-512/256 6: ',
    Hex(THashSHA2.GetHMACAsBytes(D4231, Key131, TSHA2Version.SHA512_256)));

  // The string overload of the bytes is UTF-8, as GetHMAC
  WriteLn('same: ', Hex(THashSHA2.GetHMACAsBytes(Data2, 'Jefe')) = THashSHA2.GetHMAC(Data2, 'Jefe'));
end.
