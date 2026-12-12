constructor TIPEndPoint.Create(const Address: TIPAddress; Port: Word);
begin
  Self.Address := Address;
  Self.Port := Port;
end;

// Decimal digits from Start to the end of S, without leading zeros, at most 65535.
function ReadPort(const S: string; Start: Integer; out Port: Word): Boolean;
begin
  Port := 0;
  var Count := Length(S) - Start + 1;
  if (Count < 1) or (Count > 5) or ((Count > 1) and (S[Start] = '0')) then
    Exit(False);
  var Value := 0;
  for var I := Start to Length(S) do
  begin
    if (S[I] < '0') or (S[I] > '9') then
      Exit(False);
    Value := Value * 10 + Ord(S[I]) - Ord('0');
  end;
  if Value > 65535 then
    Exit(False);
  Port := Word(Value);
  Result := True;
end;

class function TIPEndPoint.TryParse(const S: string; out EndPoint: TIPEndPoint): Boolean;
begin
  EndPoint := Default(TIPEndPoint);
  var Address: TIPAddress;
  var PortStart: Integer;
  if (S <> '') and (S[1] = '[') then
  begin
    var Close := Pos(']', S);
    if (Close = 0) or not TIPAddress.TryParse(Copy(S, 2, Close - 2), Address) or
        (Address.Family <> TAddressFamily.IPv6) then
      Exit(False);
    if (Close = Length(S)) or (S[Close + 1] <> ':') then
      Exit(False);
    PortStart := Close + 2;
  end
  else
  begin
    var Colon := Pos(':', S);
    if (Colon = 0) or not TIPAddress.TryParse(Copy(S, 1, Colon - 1), Address) or
        (Address.Family <> TAddressFamily.IPv4) then
      Exit(False);
    PortStart := Colon + 1;
  end;
  var Port: Word;
  if not ReadPort(S, PortStart, Port) then
    Exit(False);
  EndPoint := TIPEndPoint.Create(Address, Port);
  Result := True;
end;

class function TIPEndPoint.Parse(const S: string): TIPEndPoint;
begin
  if not TryParse(S, Result) then
    raise EConvertError.Create('''' + S + ''' is not a valid IP end point');
end;

function TIPEndPoint.ToString: string;
begin
  if Address.Family = TAddressFamily.IPv6 then
    Result := '[' + Address.ToString + ']:' + IntToStr(Port)
  else
    Result := Address.ToString + ':' + IntToStr(Port);
end;

class operator TIPEndPoint.Equal(const A, B: TIPEndPoint): Boolean;
begin
  Result := (A.Address = B.Address) and (A.Port = B.Port);
end;

class operator TIPEndPoint.NotEqual(const A, B: TIPEndPoint): Boolean;
begin
  Result := not (A = B);
end;

function TIPEndPoint.GetHashCode: Int64;
begin
  Result := HashCombine(Address.GetHashCode, KeyHash(Port));
end;
