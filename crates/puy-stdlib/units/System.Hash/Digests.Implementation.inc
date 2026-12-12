// The cryptographic hashes (docs/spec/stdlib/System.Hash/README.md 2, 3).

{ THashMD5 }

class function THashMD5.Create: THashMD5;
begin
  Result := Default(THashMD5);
end;

function THashMD5.Algorithm: Byte;
begin
  Result := AlgorithmMD5;
end;

procedure THashMD5.Reset;
begin
  FState := nil;
  FFinished := False;
end;

procedure THashMD5.Update(const AData: TBytes);
begin
  DigestUpdate(FState, FFinished, Algorithm, AData, Length(AData));
end;

procedure THashMD5.Update(const AData: TBytes; ALength: Integer);
begin
  DigestUpdate(FState, FFinished, Algorithm, AData, ALength);
end;

procedure THashMD5.Update(const Input: string);
begin
  var Data := TEncoding.UTF8.GetBytes(Input);
  DigestUpdate(FState, FFinished, Algorithm, Data, Length(Data));
end;

function THashMD5.GetBlockSize: Integer;
begin
  Result := 64;
end;

function THashMD5.GetHashSize: Integer;
begin
  Result := 16;
end;

function THashMD5.HashAsBytes: TBytes;
begin
  Result := DigestFinish(FState, FFinished, Algorithm);
end;

function THashMD5.HashAsString: string;
begin
  Result := HexOf(HashAsBytes);
end;

class function THashMD5.GetHashBytes(const AData: string): TBytes;
begin
  Result := HashBytes(AlgorithmMD5, TEncoding.UTF8.GetBytes(AData));
end;

class function THashMD5.GetHashBytes(const AStream: TStream): TBytes;
begin
  Result := DigestStream(AlgorithmMD5, AStream);
end;

class function THashMD5.GetHashString(const AString: string): string;
begin
  Result := HexOf(HashBytes(AlgorithmMD5, TEncoding.UTF8.GetBytes(AString)));
end;

class function THashMD5.GetHashString(const AStream: TStream): string;
begin
  Result := HexOf(DigestStream(AlgorithmMD5, AStream));
end;

class function THashMD5.GetHashBytesFromFile(const AFileName: string): TBytes;
begin
  Result := DigestFile(AlgorithmMD5, AFileName);
end;

class function THashMD5.GetHashStringFromFile(const AFileName: string): string;
begin
  Result := HexOf(DigestFile(AlgorithmMD5, AFileName));
end;

class function THashMD5.GetHMAC(const AData, AKey: string): string;
begin
  Result := HexOf(
    HmacBytes(AlgorithmMD5, TEncoding.UTF8.GetBytes(AData), TEncoding.UTF8.GetBytes(AKey))
  );
end;

class function THashMD5.GetHMACAsBytes(const AData, AKey: string): TBytes;
begin
  Result := HmacBytes(AlgorithmMD5, TEncoding.UTF8.GetBytes(AData), TEncoding.UTF8.GetBytes(AKey));
end;

class function THashMD5.GetHMACAsBytes(const AData, AKey: TBytes): TBytes;
begin
  Result := HmacBytes(AlgorithmMD5, AData, AKey);
end;

{ THashSHA1 }

class function THashSHA1.Create: THashSHA1;
begin
  Result := Default(THashSHA1);
end;

function THashSHA1.Algorithm: Byte;
begin
  Result := AlgorithmSHA1;
end;

procedure THashSHA1.Reset;
begin
  FState := nil;
  FFinished := False;
end;

procedure THashSHA1.Update(const AData: TBytes);
begin
  DigestUpdate(FState, FFinished, Algorithm, AData, Length(AData));
end;

procedure THashSHA1.Update(const AData: TBytes; ALength: Integer);
begin
  DigestUpdate(FState, FFinished, Algorithm, AData, ALength);
end;

procedure THashSHA1.Update(const Input: string);
begin
  var Data := TEncoding.UTF8.GetBytes(Input);
  DigestUpdate(FState, FFinished, Algorithm, Data, Length(Data));
end;

function THashSHA1.GetBlockSize: Integer;
begin
  Result := 64;
end;

function THashSHA1.GetHashSize: Integer;
begin
  Result := 20;
end;

function THashSHA1.HashAsBytes: TBytes;
begin
  Result := DigestFinish(FState, FFinished, Algorithm);
end;

function THashSHA1.HashAsString: string;
begin
  Result := HexOf(HashAsBytes);
end;

class function THashSHA1.GetHashBytes(const AData: string): TBytes;
begin
  Result := HashBytes(AlgorithmSHA1, TEncoding.UTF8.GetBytes(AData));
end;

class function THashSHA1.GetHashBytes(const AStream: TStream): TBytes;
begin
  Result := DigestStream(AlgorithmSHA1, AStream);
end;

class function THashSHA1.GetHashString(const AString: string): string;
begin
  Result := HexOf(HashBytes(AlgorithmSHA1, TEncoding.UTF8.GetBytes(AString)));
end;

class function THashSHA1.GetHashString(const AStream: TStream): string;
begin
  Result := HexOf(DigestStream(AlgorithmSHA1, AStream));
end;

class function THashSHA1.GetHashBytesFromFile(const AFileName: string): TBytes;
begin
  Result := DigestFile(AlgorithmSHA1, AFileName);
end;

class function THashSHA1.GetHashStringFromFile(const AFileName: string): string;
begin
  Result := HexOf(DigestFile(AlgorithmSHA1, AFileName));
end;

class function THashSHA1.GetHMAC(const AData, AKey: string): string;
begin
  Result := HexOf(
    HmacBytes(AlgorithmSHA1, TEncoding.UTF8.GetBytes(AData), TEncoding.UTF8.GetBytes(AKey))
  );
end;

class function THashSHA1.GetHMACAsBytes(const AData, AKey: string): TBytes;
begin
  Result := HmacBytes(AlgorithmSHA1, TEncoding.UTF8.GetBytes(AData), TEncoding.UTF8.GetBytes(AKey));
end;

class function THashSHA1.GetHMACAsBytes(const AData, AKey: TBytes): TBytes;
begin
  Result := HmacBytes(AlgorithmSHA1, AData, AKey);
end;

{ THashSHA2 }

class function THashSHA2.Create(AHashVersion: TSHA2Version): THashSHA2;
begin
  Result := Default(THashSHA2);
  Result.FVersion := AHashVersion;
end;

function THashSHA2.Algorithm: Byte;
begin
  Result := Sha2Algorithm(FVersion);
end;

procedure THashSHA2.Reset;
begin
  FState := nil;
  FFinished := False;
end;

procedure THashSHA2.Update(const AData: TBytes);
begin
  DigestUpdate(FState, FFinished, Algorithm, AData, Length(AData));
end;

procedure THashSHA2.Update(const AData: TBytes; ALength: Integer);
begin
  DigestUpdate(FState, FFinished, Algorithm, AData, ALength);
end;

procedure THashSHA2.Update(const Input: string);
begin
  var Data := TEncoding.UTF8.GetBytes(Input);
  DigestUpdate(FState, FFinished, Algorithm, Data, Length(Data));
end;

function THashSHA2.GetBlockSize: Integer;
begin
  if FVersion = TSHA2Version.SHA256 then
    Result := 64
  else
    Result := 128;
end;

function THashSHA2.GetHashSize: Integer;
begin
  case FVersion of
    TSHA2Version.SHA256, TSHA2Version.SHA512_256: Result := 32;
    TSHA2Version.SHA384: Result := 48;
  else
    Result := 64;
  end;
end;

function THashSHA2.HashAsBytes: TBytes;
begin
  Result := DigestFinish(FState, FFinished, Algorithm);
end;

function THashSHA2.HashAsString: string;
begin
  Result := HexOf(HashAsBytes);
end;

class function THashSHA2.GetHashBytes(const AData: string; AHashVersion: TSHA2Version): TBytes;
begin
  Result := HashBytes(Sha2Algorithm(AHashVersion), TEncoding.UTF8.GetBytes(AData));
end;

class function THashSHA2.GetHashBytes(const AStream: TStream; AHashVersion: TSHA2Version): TBytes;
begin
  Result := DigestStream(Sha2Algorithm(AHashVersion), AStream);
end;

class function THashSHA2.GetHashString(const AString: string; AHashVersion: TSHA2Version): string;
begin
  Result := HexOf(HashBytes(Sha2Algorithm(AHashVersion), TEncoding.UTF8.GetBytes(AString)));
end;

class function THashSHA2.GetHashString(const AStream: TStream; AHashVersion: TSHA2Version): string;
begin
  Result := HexOf(DigestStream(Sha2Algorithm(AHashVersion), AStream));
end;

class function THashSHA2.GetHashBytesFromFile(
  const AFileName: string;
  AHashVersion: TSHA2Version
): TBytes;
begin
  Result := DigestFile(Sha2Algorithm(AHashVersion), AFileName);
end;

class function THashSHA2.GetHashStringFromFile(
  const AFileName: string;
  AHashVersion: TSHA2Version
): string;
begin
  Result := HexOf(DigestFile(Sha2Algorithm(AHashVersion), AFileName));
end;

class function THashSHA2.GetHMAC(const AData, AKey: string; AHashVersion: TSHA2Version): string;
begin
  Result := HexOf(
    HmacBytes(
      Sha2Algorithm(AHashVersion),
      TEncoding.UTF8.GetBytes(AData),
      TEncoding.UTF8.GetBytes(AKey)
    )
  );
end;

class function THashSHA2.GetHMACAsBytes(
  const AData, AKey: string;
  AHashVersion: TSHA2Version
): TBytes;
begin
  Result := HmacBytes(
    Sha2Algorithm(AHashVersion),
    TEncoding.UTF8.GetBytes(AData),
    TEncoding.UTF8.GetBytes(AKey)
  );
end;

class function THashSHA2.GetHMACAsBytes(
  const AData, AKey: TBytes;
  AHashVersion: TSHA2Version
): TBytes;
begin
  Result := HmacBytes(Sha2Algorithm(AHashVersion), AData, AKey);
end;
