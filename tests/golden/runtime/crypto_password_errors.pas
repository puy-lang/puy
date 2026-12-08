// puy-test: random=1234567890123
program CryptoPasswordErrors;

// The errors of TPasswordHash (docs/spec/stdlib/Puy.Crypto/README.md 10.4): a string that is not
// a PHC string of Argon2 within the limits raises ECryptoError (not False, so that a damaged
// stored hash is not hidden), and parameters out of range raise EArgumentOutOfRangeException.
uses
  System.SysUtils, Puy.Crypto;

const
  Salt = 'c29tZXNhbHQ';
  Hash = 'nf65EOgLrQMR/uIPnA4rEsF5h7TKyQwu9U1bMCHGi/4';
  Malformed: array[0..23] of string = (
    '',
    'argon2id$v=19$m=256,t=2,p=1$' + Salt + '$' + Hash,
    '$scrypt$v=19$m=256,t=2,p=1$' + Salt + '$' + Hash,
    '$argon2ID$v=19$m=256,t=2,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=18$m=256,t=2,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=256,t=2,p=1$' + Salt,
    '$argon2id$v=19$m=256,t=2,p=1$' + Salt + '$' + Hash + '$',
    '$argon2id$v=19$t=2,m=256,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=256,t=2$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=256,t=2,p=1,keyid=AA$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=0256,t=2,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=+256,t=2,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=256,t=0,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=1048577,t=2,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=256,t=101,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=256,t=2,p=17$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=15,t=2,p=2$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=99999999999,t=2,p=1$' + Salt + '$' + Hash,
    '$argon2id$v=19$m=256,t=2,p=1$c29tZXNhbHQ=$' + Hash,
    '$argon2id$v=19$m=256,t=2,p=1$c29tZXNhbHR$' + Hash,
    '$argon2id$v=19$m=256,t=2,p=1$c29tZXNh$' + Hash,
    '$argon2id$v=19$m=256,t=2,p=1$' + Salt + '$nf65',
    '$argon2id$v=19$m=256,t=2,p=1$' + Salt + '$' + Hash + Hash,
    '$argon2id$v=19$m=256,t=2,p=1$' + Salt + '$' + Hash + '!');

procedure Fails(const What: string; P: TProc);
begin
  try
    P();
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

function Small: TArgon2Params;
begin
  Result := TArgon2Params.Default;
  Result.MemoryKiB := 64;
  Result.Iterations := 1;
end;

procedure WithParam(const Name: string; Value: Integer);
begin
  var P := Small;
  if Name = 'MemoryKiB' then
    P.MemoryKiB := Value
  else if Name = 'Iterations' then
    P.Iterations := Value
  else if Name = 'Parallelism' then
    P.Parallelism := Value
  else if Name = 'SaltLength' then
    P.SaltLength := Value
  else
    P.HashLength := Value;
  Fails(Name + ' ' + IntToStr(Value),
    procedure
    begin
      TPasswordHash.Hash('pw', P);
    end);
end;

begin
  for var S in Malformed do
  begin
    Fails('Verify', procedure begin TPasswordHash.Verify('password', S); end);
    Fails('NeedsRehash', procedure begin TPasswordHash.NeedsRehash(S); end);
  end;

  WithParam('MemoryKiB', 7);
  WithParam('MemoryKiB', 1048577);
  WithParam('Iterations', 0);
  WithParam('Iterations', 101);
  WithParam('Parallelism', 0);
  WithParam('Parallelism', 17);
  WithParam('SaltLength', 15);
  WithParam('SaltLength', 65);
  WithParam('HashLength', 15);
  WithParam('HashLength', 65);
  // The least memory grows with the lanes: 8 KiB for each
  var P := Small;
  P.Parallelism := 9;
  Fails('MemoryKiB 64 with 9 lanes', procedure begin TPasswordHash.Hash('pw', P); end);
  Fails('NeedsRehash with 9 lanes',
    procedure
    begin
      TPasswordHash.NeedsRehash('$argon2id$v=19$m=256,t=2,p=1$' + Salt + '$' + Hash, P);
    end);
  // The bounds themselves are accepted
  P := Small;
  P.MemoryKiB := 8;
  P.SaltLength := 64;
  P.HashLength := 64;
  WriteLn('bounds: ', TPasswordHash.Verify('pw', TPasswordHash.Hash('pw', P)));
end.
