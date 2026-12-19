constructor TTcpDialer.Create(const Host: string; Port: Word);
begin
  inherited Create;
  if Host = '' then
    raise EArgumentException.Create('TTcpDialer.Create: the host name is empty');
  FHost := Host;
  FPort := Port;
end;

function TTcpDialer.Dial(Timeout: Integer): TIOStream;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TTcpDialer.Dial: the timeout must be -1 or more');
  Result := TTcpClient.Connect(FHost, FPort, Timeout);
end;

// The host in brackets when it holds a colon (an IPv6 literal), as in TIPEndPoint.ToString.
function TTcpDialer.Address: string;
begin
  if Pos(':', FHost) > 0 then
    Result := 'tcp://[' + FHost + ']:' + IntToStr(FPort)
  else
    Result := 'tcp://' + FHost + ':' + IntToStr(FPort);
end;
