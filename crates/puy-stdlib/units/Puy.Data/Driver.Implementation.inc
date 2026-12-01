{ TDbDriver }

function TDbDriver.MaxConnections(const ConnectionString: string): Integer;
begin
  Result := 0;
end;

{ TDbDriverConnection }

function TDbDriverConnection.IsBroken: Boolean;
begin
  Result := False;
end;

procedure TDbDriverConnection.ResetSession;
begin
end;

{ TDbDriverStatement }

function TDbDriverStatement.ParamCount: Integer;
begin
  Result := -1;
end;

{ TDbDrivers }

var
  // The registered drivers and their names in lowercase ASCII, at the same indices
  DbDriverNames: TArray<string>;
  DbDriverList: TArray<TDbDriver>;

function DbDriverIndex(const Name: string): Integer;
var
  Key: string;
  I: Integer;
begin
  Key := LowerCase(Name);
  for I := 0 to High(DbDriverNames) do
    if DbDriverNames[I] = Key then
      Exit(I);
  Result := -1;
end;

class procedure TDbDrivers.Register(const Name: string; const Driver: TDbDriver);
var
  N: Integer;
begin
  if Name = '' then
    raise EArgumentException.Create('TDbDrivers.Register: the name is empty');
  if Driver = nil then
    raise EArgumentNilException.Create('TDbDrivers.Register: the driver is nil');
  if DbDriverIndex(Name) >= 0 then
    raise EDbError.Create('a database driver named ''' + Name + ''' is already registered');
  N := Length(DbDriverNames);
  SetLength(DbDriverNames, N + 1);
  SetLength(DbDriverList, N + 1);
  DbDriverNames[N] := LowerCase(Name);
  DbDriverList[N] := Driver;
end;

class procedure TDbDrivers.Unregister(const Name: string);
var
  I, J: Integer;
begin
  I := DbDriverIndex(Name);
  if I < 0 then
    Exit;
  for J := I to High(DbDriverNames) - 1 do
  begin
    DbDriverNames[J] := DbDriverNames[J + 1];
    DbDriverList[J] := DbDriverList[J + 1];
  end;
  SetLength(DbDriverNames, Length(DbDriverNames) - 1);
  SetLength(DbDriverList, Length(DbDriverList) - 1);
end;

class function TDbDrivers.Find(const Name: string): TDbDriver;
var
  I: Integer;
begin
  I := DbDriverIndex(Name);
  if I < 0 then
    Exit(nil);
  Result := DbDriverList[I];
end;
