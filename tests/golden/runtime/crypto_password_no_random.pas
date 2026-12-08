// puy-test: no-random
program CryptoPasswordNoRandom;

// Without a source of random numbers, TPasswordHash.Hash raises ENotSupportedException (it needs
// a salt), while Verify and NeedsRehash still work (docs/spec/stdlib/Puy.Crypto/README.md 10.5).
uses
  System.SysUtils, Puy.Crypto;

const
  Reference =
    '$argon2id$v=19$m=256,t=2,p=1$c29tZXNhbHQ$nf65EOgLrQMR/uIPnA4rEsF5h7TKyQwu9U1bMCHGi/4';

begin
  try
    TPasswordHash.Hash('pw');
    WriteLn('Hash: no exception');
  except
    on E: ENotSupportedException do
      WriteLn('Hash: ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('Verify: ', TPasswordHash.Verify('password', Reference));
  WriteLn('NeedsRehash: ', TPasswordHash.NeedsRehash(Reference));
end.
