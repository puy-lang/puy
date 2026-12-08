// puy-test: random=1234567890123
program CryptoPassword;

// TPasswordHash of Puy.Crypto (docs/spec/stdlib/Puy.Crypto/README.md 10): Verify against the
// PHC strings of the Argon2 reference implementation (Argon2id, Argon2i of versions 19 and 16),
// new hashes with the default and other parameters, the secret (pepper), passwords as UTF-8,
// and NeedsRehash. The runner's source repeats the 8 bytes of the seed, so the salt is fixed
// here and a new hash is a known answer (checked against another implementation).
uses
  System.SysUtils, Puy.Crypto;

const
  // "password" with the salt "somesalt", from the reference implementation's tests
  Reference: array[0..5] of string = (
    '$argon2id$v=19$m=256,t=2,p=1$c29tZXNhbHQ$nf65EOgLrQMR/uIPnA4rEsF5h7TKyQwu9U1bMCHGi/4',
    '$argon2id$v=19$m=256,t=2,p=2$c29tZXNhbHQ$bQk8UB/VmZZF4Oo79iDXuL5/0ttZwg2f/5U52iv1cDc',
    '$argon2i$v=19$m=256,t=2,p=1$c29tZXNhbHQ$iekCn0Y3spW+sCcFanM2xBT63UP2sghkUoHLIUpWRS8',
    '$argon2i$v=19$m=256,t=2,p=2$c29tZXNhbHQ$T/XOJ2mh1/TIpJHfCdQan76Q5esCFVoT5MAeIM1Oq2E',
    '$argon2i$v=16$m=256,t=2,p=1$c29tZXNhbHQ$/U3YPXYsSb3q9XxHvc0MLxur+GP960kN9j7emXX8zwY',
    // Without v=, the version is 16
    '$argon2i$m=256,t=2,p=2$c29tZXNhbHQ$tsEVYKap1h6scGt5ovl9aLRGOqOth+AMB+KwHpDFZPs');

function Small: TArgon2Params;
begin
  Result := TArgon2Params.Default;
  Result.MemoryKiB := 64;
  Result.Iterations := 1;
end;

begin
  WriteLn('reference:');
  for var S in Reference do
    WriteLn('  ', TPasswordHash.Verify('password', S), ' ', TPasswordHash.Verify('passwore', S),
      ' needs rehash ', TPasswordHash.NeedsRehash(S));

  // The default parameters: m=19456, t=2, p=1, a salt of 16 bytes and a hash of 32
  var D := TArgon2Params.Default;
  WriteLn('default: m=', D.MemoryKiB, ' t=', D.Iterations, ' p=', D.Parallelism, ' salt ',
    D.SaltLength, ' hash ', D.HashLength, ' secret ', Length(D.Secret));
  var H := TPasswordHash.Hash('correct horse battery staple');
  WriteLn('hash: ', H);
  WriteLn('  verify ', TPasswordHash.Verify('correct horse battery staple', H), ' ',
    TPasswordHash.Verify('Correct horse battery staple', H), ' ', TPasswordHash.Verify('', H));
  WriteLn('  needs rehash ', TPasswordHash.NeedsRehash(H), ' ',
    TPasswordHash.NeedsRehash(H, Small));

  // Other costs and lengths
  var P := Small;
  P.Parallelism := 2;
  P.SaltLength := 32;
  P.HashLength := 16;
  H := TPasswordHash.Hash('pw', P);
  WriteLn('params: ', H);
  WriteLn('  verify ', TPasswordHash.Verify('pw', H), ', needs rehash ',
    TPasswordHash.NeedsRehash(H, P), ' ', TPasswordHash.NeedsRehash(H));
  var Q := P;
  Q.HashLength := 32;
  WriteLn('  other hash length needs rehash ', TPasswordHash.NeedsRehash(H, Q));
  // A stronger hash than the parameters is made again as well
  Q := P;
  Q.Iterations := 2;
  H := TPasswordHash.Hash('pw', Q);
  WriteLn('  stronger needs rehash ', TPasswordHash.NeedsRehash(H, P));

  // A secret is mixed into the hash but not written in the string
  P := Small;
  P.Secret := TEncoding.UTF8.GetBytes('pepper');
  H := TPasswordHash.Hash('pw', P);
  WriteLn('secret: ', H);
  WriteLn('  with it ', TPasswordHash.Verify('pw', H, P), ', without ',
    TPasswordHash.Verify('pw', H));
  var Other := P;
  Other.Secret := TEncoding.UTF8.GetBytes('salt');
  WriteLn('  other secret ', TPasswordHash.Verify('pw', H, Other), ', needs rehash ',
    TPasswordHash.NeedsRehash(H, Other));

  // Passwords are hashed as UTF-8; an unpaired surrogate is U+FFFD, as in TEncoding.UTF8
  H := TPasswordHash.Hash('パスワード', Small);
  WriteLn('utf-8: ', TPasswordHash.Verify('パスワード', H), ' ', TPasswordHash.Verify('パスワ', H));
  H := TPasswordHash.Hash('a' + #$D800, Small);
  WriteLn('surrogate: ', TPasswordHash.Verify('a' + #$FFFD, H));

  // Two hashes of one password differ by their salts, here the same as the source repeats
  WriteLn('salt: ', TPasswordHash.Hash('pw', Small) = TPasswordHash.Hash('pw', Small));
end.
