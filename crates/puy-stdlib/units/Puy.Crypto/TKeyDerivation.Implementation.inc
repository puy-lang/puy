{ TKeyDerivation }

class function TKeyDerivation.Hkdf(
  Algorithm: THashAlgorithm;
  const Salt, InputKey, Info: TBytes;
  Length: Integer
): TBytes;
begin
  var MaxLength := 255 * HashSize(Algorithm);
  if (Length < 0) or (Length > MaxLength) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'Length %d is out of range 0..%d',
      [Length, MaxLength]
    );
  Result := DeriveHkdf(Ord(Algorithm), Salt, InputKey, Info, Length);
end;

procedure CheckPbkdf2(Iterations, Length: Integer);
begin
  if Iterations <= 0 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'Iterations must be positive, found %d',
      [Iterations]
    );
  if Length < 0 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'Length must not be negative, found %d',
      [Length]
    );
end;

class function TKeyDerivation.Pbkdf2(
  Algorithm: THashAlgorithm;
  const Password: string;
  const Salt: TBytes;
  Iterations, Length: Integer
): TBytes;
begin
  CheckPbkdf2(Iterations, Length);
  Result := DerivePbkdf2Text(Ord(Algorithm), Password, Salt, Iterations, Length);
end;

class function TKeyDerivation.Pbkdf2(
  Algorithm: THashAlgorithm;
  const Password, Salt: TBytes;
  Iterations, Length: Integer
): TBytes;
begin
  CheckPbkdf2(Iterations, Length);
  Result := DerivePbkdf2(Ord(Algorithm), Password, Salt, Iterations, Length);
end;
