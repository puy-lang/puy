constructor TUnixDialer.Create(const Path: string);
begin
  inherited Create;
  if Path = '' then
    raise EArgumentException.Create('TUnixDialer.Create: the path is empty');
  FPath := Path;
end;

function TUnixDialer.Dial(Timeout: Integer): TIOStream;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TUnixDialer.Dial: the timeout must be -1 or more');
  Result := TUnixClient.Connect(FPath, Timeout);
end;

function TUnixDialer.Address: string;
begin
  Result := 'unix:' + FPath;
end;
