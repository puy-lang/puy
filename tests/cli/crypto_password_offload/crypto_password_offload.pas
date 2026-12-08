program CryptoPasswordOffload;

// TPasswordHash through the puy command, whose host computes Argon2 on its pool of threads
// (docs/spec/stdlib/Puy.Crypto/README.md 10.5): the hash, the password, the salt and the secret
// go to the thread and the results come back. The calls run in a task while the program task
// waits, so that the host does not run them in place (it does while one task is alone).
// The golden cases run without the pool.
uses
  System.SysUtils, Puy.Crypto, Puy.Tasks;

const
  Reference =
    '$argon2id$v=19$m=256,t=2,p=2$c29tZXNhbHQ$bQk8UB/VmZZF4Oo79iDXuL5/0ttZwg2f/5U52iv1cDc';

function Small: TArgon2Params;
begin
  Result := TArgon2Params.Default;
  Result.MemoryKiB := 64;
  Result.Iterations := 1;
end;

procedure Run;
begin
  WriteLn('reference: ', TPasswordHash.Verify('password', Reference), ' ',
    TPasswordHash.Verify('passwore', Reference));

  var H := TPasswordHash.Hash('pw', Small);
  WriteLn('prefix: ', H.StartsWith('$argon2id$v=19$m=64,t=1,p=1$'));
  WriteLn('verify: ', TPasswordHash.Verify('pw', H), ' ', TPasswordHash.Verify('pW', H));
  WriteLn('salted: ', H <> TPasswordHash.Hash('pw', Small));

  var P := Small;
  P.Secret := TEncoding.UTF8.GetBytes('pepper');
  H := TPasswordHash.Hash('pw', P);
  WriteLn('secret: ', TPasswordHash.Verify('pw', H, P), ' ', TPasswordHash.Verify('pw', H));

  // The default parameters
  H := TPasswordHash.Hash('correct horse battery staple');
  WriteLn('default: ', TPasswordHash.Verify('correct horse battery staple', H), ' ',
    TPasswordHash.NeedsRehash(H));
end;

begin
  TTask.Future(Run).Wait;
end.
