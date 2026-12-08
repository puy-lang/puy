program CryptoEquals;

// TCrypto.SecureEquals of Puy.Crypto (docs/spec/stdlib/Puy.Crypto/README.md 5): equal values,
// values that differ in one byte, values of different lengths, and strings compared by their
// UTF-16 code units, as `=` compares them (unpaired surrogates are not made U+FFFD).
uses
  System.SysUtils, Puy.Crypto;

function B(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

var
  Empty, Empty2: TBytes;

begin
  WriteLn('bytes equal: ', TCrypto.SecureEquals(B('secret token'), B('secret token')));
  WriteLn('bytes first differs: ', TCrypto.SecureEquals(B('secret token'), B('Secret token')));
  WriteLn('bytes last differs: ', TCrypto.SecureEquals(B('secret token'), B('secret tokem')));
  WriteLn('bytes shorter: ', TCrypto.SecureEquals(B('secret token'), B('secret toke')));
  WriteLn('bytes longer: ', TCrypto.SecureEquals(B('secret'), B('secret token')));
  WriteLn('bytes empty: ', TCrypto.SecureEquals(Empty, Empty2));
  WriteLn('bytes empty and not: ', TCrypto.SecureEquals(Empty, B('x')));

  WriteLn('strings equal: ', TCrypto.SecureEquals('パスワード', 'パスワード'));
  WriteLn('strings differ: ', TCrypto.SecureEquals('パスワード', 'パスワート'));
  WriteLn('strings lengths: ', TCrypto.SecureEquals('abc', 'abcd'));
  WriteLn('strings empty: ', TCrypto.SecureEquals('', ''));
  // Case matters
  WriteLn('strings case: ', TCrypto.SecureEquals('Token', 'token'));
  // Unpaired surrogates are compared as they are, as with `=`
  WriteLn('surrogates differ: ', TCrypto.SecureEquals(#$D800, #$DC01), ' ', #$D800 = #$DC01);
  WriteLn('surrogates equal: ', TCrypto.SecureEquals('a' + #$D800, 'a' + #$D800));
  WriteLn('surrogate and U+FFFD: ', TCrypto.SecureEquals(#$D800, #$FFFD));
end.
