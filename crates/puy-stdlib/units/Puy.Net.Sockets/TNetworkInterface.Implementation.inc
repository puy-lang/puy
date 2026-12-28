class function TNetworkInterface.All: TArray<TNetworkInterface>;
begin
  var Natives: TArray<TNativeNetworkInterface>;
  try
    Natives := ListInterfaces;
  except
    on E: EInOutError do
      raise SocketError(E);
  end;
  SetLength(Result, Length(Natives));
  for var I := 0 to High(Natives) do
  begin
    Result[I].Name := Natives[I].Name;
    Result[I].Index := Natives[I].Index;
    Result[I].IsUp := Natives[I].IsUp;
    Result[I].IsLoopback := Natives[I].IsLoopback;
    SetLength(Result[I].Addresses, Length(Natives[I].Addresses));
    for var J := 0 to High(Natives[I].Addresses) do
    begin
      Result[I].Addresses[J].Address := TIPAddress.FromBytes(Natives[I].Addresses[J].Address);
      Result[I].Addresses[J].PrefixLength := Natives[I].Addresses[J].PrefixLength;
    end;
  end;
end;
