{ TArgon2Params }

class function TArgon2Params.Default: TArgon2Params;
begin
  Result := System.Default(TArgon2Params);
  Result.MemoryKiB := 19456;
  Result.Iterations := 2;
  Result.Parallelism := 1;
  Result.SaltLength := 16;
  Result.HashLength := 32;
end;

{ TPasswordHash }

procedure CheckParamRange(const Name: string; Value, MinValue, MaxValue: Integer);
begin
  if (Value < MinValue) or (Value > MaxValue) then
    raise EArgumentOutOfRangeException.CreateFmt(
      '%s %d is out of range %d..%d',
      [Name, Value, MinValue, MaxValue]
    );
end;

// The limits of the costs are those Verify reads in a PHC string (Puy.Crypto.Native)
procedure CheckArgon2Params(const Params: TArgon2Params);
begin
  CheckParamRange('Parallelism', Params.Parallelism, 1, PasswordMaxParallelism);
  CheckParamRange(
    'MemoryKiB',
    Params.MemoryKiB,
    PasswordMemoryPerLaneKib * Params.Parallelism,
    PasswordMaxMemoryKib
  );
  CheckParamRange('Iterations', Params.Iterations, 1, PasswordMaxIterations);
  CheckParamRange('SaltLength', Params.SaltLength, 16, 64);
  CheckParamRange('HashLength', Params.HashLength, 16, 64);
end;

// Raises ECryptoError when Encoded is not a PHC string of Argon2 within the limits
procedure CheckEncoded(const Encoded: string);
begin
  var Reason := PasswordCheck(Encoded);
  if Reason <> '' then
    raise ECryptoError.Create('the password hash is malformed: ' + Reason);
end;

class function TPasswordHash.Hash(const Password: string): string;
begin
  Result := Hash(Password, TArgon2Params.Default);
end;

class function TPasswordHash.Hash(const Password: string; const Params: TArgon2Params): string;
begin
  CheckArgon2Params(Params);
  Result := PasswordHash(
    Password,
    Params.MemoryKiB,
    Params.Iterations,
    Params.Parallelism,
    Params.SaltLength,
    Params.HashLength,
    Params.Secret
  );
end;

class function TPasswordHash.Verify(const Password, Encoded: string): Boolean;
begin
  CheckEncoded(Encoded);
  Result := PasswordVerify(Password, Encoded, nil);
end;

class function TPasswordHash.Verify(
  const Password, Encoded: string;
  const Params: TArgon2Params
): Boolean;
begin
  CheckEncoded(Encoded);
  Result := PasswordVerify(Password, Encoded, Params.Secret);
end;

class function TPasswordHash.NeedsRehash(const Encoded: string): Boolean;
begin
  Result := NeedsRehash(Encoded, TArgon2Params.Default);
end;

class function TPasswordHash.NeedsRehash(
  const Encoded: string;
  const Params: TArgon2Params
): Boolean;
begin
  CheckArgon2Params(Params);
  CheckEncoded(Encoded);
  Result := PasswordNeedsRehash(
    Encoded,
    Params.MemoryKiB,
    Params.Iterations,
    Params.Parallelism,
    Params.SaltLength,
    Params.HashLength
  );
end;
