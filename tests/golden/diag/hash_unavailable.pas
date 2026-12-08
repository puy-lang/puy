program HashUnavailable;

// The versions of SHA-2 that System.Hash does not provide (ring has no SHA-224 nor SHA-512/224)
// are E3022 with the version to use instead (docs/spec/stdlib/System.Hash/README.md 5).
uses System.Hash;

begin
  WriteLn(THashSHA2.GetHashString('abc', TSHA2Version.SHA224));
  var H := THashSHA2.Create(TSHA2Version.SHA512_224);
  H.Update('abc');
  // A name in neither the type nor the list stays E0700
  WriteLn(Ord(TSHA2Version.SHA3));
end.
