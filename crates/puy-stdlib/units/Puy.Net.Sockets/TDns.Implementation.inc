// The ESocketError of a host failure, with its kind and OS code.
function SocketError(E: EInOutError): ESocketError;
begin
  Result := ESocketError.Create(E.Message);
  Result.ErrorKind := E.ErrorKind;
  Result.ErrorCode := E.ErrorCode;
end;

class function TDns.Resolve(const Host: string): TArray<TIPAddress>;
begin
  if Host = '' then
    raise EArgumentException.Create('TDns.Resolve: the host name is empty');
  var Addresses: TArray<TBytes>;
  try
    Addresses := ResolveHost(Host);
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  SetLength(Result, Length(Addresses));
  for var I := 0 to High(Addresses) do
    Result[I] := TIPAddress.FromBytes(Addresses[I]);
end;
