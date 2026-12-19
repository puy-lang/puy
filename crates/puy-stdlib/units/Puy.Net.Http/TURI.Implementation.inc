function DefaultPort(const Scheme: string): Integer;
begin
  if SameAscii(Scheme, 'http') then
    Exit(80);
  if SameAscii(Scheme, 'https') then
    Exit(443);
  Result := -1;
end;

function SchemeColon(const S: string): Integer;
begin
  if (S = '') or not IsAsciiLetter(S[1]) then
    Exit(0);
  for var I := 2 to Length(S) do
  begin
    var C := S[I];
    if C = ':' then
      Exit(I);
    if not (IsAsciiLetter(C) or IsDigit(C) or (C = '+') or (C = '-') or (C = '.')) then
      Exit(0);
  end;
  Result := 0;
end;

function PercentByte(const S: string; Index: Integer): Integer;
begin
  if Length(S) - Index < 2 then
    Exit(-1);
  var Hi := HexDigit(S[Index + 1]);
  var Lo := HexDigit(S[Index + 2]);
  if (Hi < 0) or (Lo < 0) then
    Exit(-1);
  Result := 16 * Hi + Lo;
end;

function InvalidPercent(const S: string; Index: Integer): string;
begin
  Result := '`' + Copy(S, Index, 3) + '` is not a valid percent-encoding';
end;

function IsUnreserved(C: Char): Boolean;
begin
  Result := IsAsciiLetter(C) or IsDigit(C) or (C = '-') or (C = '.') or (C = '_') or (C = '~');
end;

procedure CheckUriText(const S, ErrorPrefix: string);
begin
  var I := 1;
  while I <= Length(S) do
  begin
    var C := S[I];
    if (Ord(C) < $21) or (Ord(C) > $7E) then
      raise EArgumentException.Create(
        ErrorPrefix + 'it contains a character that must be percent-encoded'
      );
    if C = '%' then
    begin
      if PercentByte(S, I) < 0 then
        raise EArgumentException.Create(ErrorPrefix + InvalidPercent(S, I));
      Inc(I, 2);
    end;
    Inc(I);
  end;
end;

procedure ParseAuthority(const S, ErrorPrefix: string; var URI: TURI);
begin
  var At := 0;
  for var I := Length(S) downto 1 do
    if S[I] = '@' then
    begin
      At := I;
      Break;
    end;
  if At <> 0 then
  begin
    var UserInfo := Copy(S, 1, At - 1);
    var Separator := Pos(':', UserInfo);
    if Separator = 0 then
      URI.UserName := UserInfo
    else
    begin
      URI.UserName := Copy(UserInfo, 1, Separator - 1);
      URI.Password := Copy(UserInfo, Separator + 1, Length(UserInfo));
    end;
  end;

  var HostPort := Copy(S, At + 1, Length(S));
  var PortText := '';
  if Copy(HostPort, 1, 1) = '[' then
  begin
    var Closing := Pos(']', HostPort);
    if Closing = 0 then
      raise EArgumentException.Create(ErrorPrefix + 'the IPv6 address is not closed');
    URI.Host := Copy(HostPort, 2, Closing - 2);
    var Address: TIPAddress;
    if not TIPAddress.TryParse(URI.Host, Address) or (Address.Family <> TAddressFamily.IPv6) then
      raise EArgumentException.Create(ErrorPrefix + 'the IPv6 address is not valid');
    if Closing < Length(HostPort) then
    begin
      if HostPort[Closing + 1] <> ':' then
        raise EArgumentException.Create(ErrorPrefix + 'the port is not valid');
      PortText := Copy(HostPort, Closing + 2, Length(HostPort));
    end;
  end
  else
  begin
    var Colon := Pos(':', HostPort);
    if Colon = 0 then
      URI.Host := HostPort
    else
    begin
      URI.Host := Copy(HostPort, 1, Colon - 1);
      PortText := Copy(HostPort, Colon + 1, Length(HostPort));
    end;
  end;
  URI.Host := LowerCase(URI.Host);
  if PortText <> '' then
  begin
    var PortValue: Int64;
    if not ReadDecimal(PortText, 65535, PortValue) then
      raise EArgumentException.Create(ErrorPrefix + 'the port is not valid');
    URI.Port := Integer(PortValue);
  end;
end;

function ParseUri(const S: string; RequireScheme: Boolean): TURI;
begin
  var Colon := SchemeColon(S);
  if RequireScheme and (Colon = 0) then
    raise EArgumentException.Create('`' + S + '` is not an absolute URI');
  var ErrorPrefix := '`' + S + '` is not a valid URI';
  if not RequireScheme then
    ErrorPrefix := ErrorPrefix + ' reference';
  ErrorPrefix := ErrorPrefix + ': ';
  CheckUriText(S, ErrorPrefix);

  Result := Default(TURI);
  Result.Scheme := LowerCase(Copy(S, 1, Max(0, Colon - 1)));
  Result.Port := -1;
  var Start := Colon + 1;
  Result.FHasAuthority := Copy(S, Start, 2) = '//';
  if Result.FHasAuthority then
  begin
    Inc(Start, 2);
    var Stop := Start;
    while (Stop <= Length(S)) and (Pos(string(S[Stop]), '/?#') = 0) do
      Inc(Stop);
    ParseAuthority(Copy(S, Start, Stop - Start), ErrorPrefix, Result);
    Start := Stop;
  end;

  var FragmentStart := PosEx('#', S, Start);
  if FragmentStart > 0 then
    Result.Fragment := Copy(S, FragmentStart + 1, Length(S))
  else
    FragmentStart := Length(S) + 1;
  var QueryStart := PosEx('?', S, Start);
  Result.FHasQuery := (QueryStart > 0) and (QueryStart < FragmentStart);
  if Result.FHasQuery then
    Result.Query := Copy(S, QueryStart + 1, FragmentStart - QueryStart - 1)
  else
    QueryStart := FragmentStart;

  Result.Path := Copy(S, Start, QueryStart - Start);
end;

constructor TURI.Create(const S: string);
begin
  Self := ParseUri(S, True);
  if Port = -1 then
    Port := DefaultPort(Scheme);
end;

class function TURI.ComposeURI(
  const Scheme, UserName, Password, Host: string;
  Port: Integer;
  const Path, Query, Fragment: string
): string;
begin
  Result := Scheme + ':';
  if Host <> '' then
  begin
    Result := Result + '//';
    if (UserName <> '') or (Password <> '') then
    begin
      Result := Result + UserName;
      if Password <> '' then
        Result := Result + ':' + Password;
      Result := Result + '@';
    end;
    if Pos(':', Host) <> 0 then
      Result := Result + '[' + Host + ']'
    else
      Result := Result + Host;
    if (Port <> -1) and (Port <> DefaultPort(Scheme)) then
      Result := Result + ':' + IntToStr(Port);
  end;
  Result := Result + Path;
  if Query <> '' then
    Result := Result + '?' + Query;
  if Fragment <> '' then
    Result := Result + '#' + Fragment;
end;

function TURI.ToString: string;
begin
  Result := ComposeURI(Scheme, UserName, Password, Host, Port, Path, Query, Fragment);
end;

function LastSlash(const S: string): Integer;
begin
  for var I := Length(S) downto 1 do
    if S[I] = '/' then
      Exit(I);
  Result := 0;
end;

// RFC 3986 section 5.2.4. Only literal ASCII dots and slashes affect the path.
function RemoveDotSegments(const Path: string): string;
begin
  var Input := TEncoding.UTF8.GetBytes(Path);
  var Output: TBytes;
  SetLength(Output, Length(Input));
  var Start := 0;
  var OutLen := 0;
  while Start < Length(Input) do
  begin
    var HasSlash := Input[Start] = Ord('/');
    var Segment := Start;
    if HasSlash then
      Inc(Segment);
    var Stop := Segment;
    while (Stop < Length(Input)) and (Input[Stop] <> Ord('/')) do
      Inc(Stop);
    var Size := Stop - Segment;
    var Dot := (Size = 1) and (Input[Segment] = Ord('.'));
    var DotDot := (Size = 2) and (Input[Segment] = Ord('.')) and (Input[Segment + 1] = Ord('.'));
    if Dot or DotDot then
    begin
      if HasSlash then
      begin
        if DotDot then
        begin
          while (OutLen > 0) and (Output[OutLen - 1] <> Ord('/')) do
            Dec(OutLen);
          if OutLen > 0 then
            Dec(OutLen);
        end;
        if Stop = Length(Input) then
        begin
          Output[OutLen] := Ord('/');
          Inc(OutLen);
        end;
      end
      else if Stop < Length(Input) then
        Inc(Stop);
    end
    else
    begin
      BytesCopy(Output, OutLen, Input, Start, Stop - Start);
      Inc(OutLen, Stop - Start);
    end;
    Start := Stop;
  end;
  Result := TEncoding.UTF8.GetString(Output, 0, OutLen);
end;

function TURI.Resolve(const Reference: string): TURI;
begin
  Result := ParseUri(Reference, False);
  if Result.Scheme <> '' then
    Result.Path := RemoveDotSegments(Result.Path)
  else
  begin
    Result.Scheme := Scheme;
    if Result.FHasAuthority then
      Result.Path := RemoveDotSegments(Result.Path)
    else
    begin
      Result.FHasAuthority := FHasAuthority or (Host <> '');
      Result.UserName := UserName;
      Result.Password := Password;
      Result.Host := Host;
      Result.Port := Port;
      if Result.Path = '' then
      begin
        Result.Path := Path;
        if not Result.FHasQuery then
          Result.Query := Query;
      end
      else
      begin
        if Result.Path[1] <> '/' then
        begin
          if Result.FHasAuthority and (Path = '') then
            Result.Path := '/' + Result.Path
          else
            Result.Path := Copy(Path, 1, LastSlash(Path)) + Result.Path;
        end;
        Result.Path := RemoveDotSegments(Result.Path);
      end;
    end;
  end;
  if Result.Port = -1 then
    Result.Port := DefaultPort(Result.Scheme);
end;

class function TURI.URLEncode(const S: string; SpaceAsPlus: Boolean): string;
const
  Hex = '0123456789ABCDEF';
begin
  var Input := TEncoding.UTF8.GetBytes(S);
  var Output: TBytes;
  SetLength(Output, Length(Input) * 3);
  var N := 0;
  for var B in Input do
  begin
    if IsUnreserved(Chr(B)) then
      Output[N] := B
    else if SpaceAsPlus and (B = 32) then
      Output[N] := Ord('+')
    else
    begin
      Output[N] := Ord('%');
      Output[N + 1] := Ord(Hex[(B shr 4) + 1]);
      Output[N + 2] := Ord(Hex[(B and 15) + 1]);
      Inc(N, 2);
    end;
    Inc(N);
  end;
  Result := TEncoding.UTF8.GetString(Output, 0, N);
end;

class function TURI.URLDecode(const S: string; PlusAsSpace: Boolean): string;
begin
  var Input := TEncoding.UTF8.GetBytes(S);
  var Output: TBytes;
  SetLength(Output, Length(Input));
  var Index := 0;
  var N := 0;
  while Index < Length(Input) do
  begin
    var B := Input[Index];
    if B = Ord('%') then
    begin
      var Hi := -1;
      var Lo := -1;
      if Length(Input) - Index >= 3 then
      begin
        Hi := HexDigit(Chr(Input[Index + 1]));
        Lo := HexDigit(Chr(Input[Index + 2]));
      end;
      if (Hi < 0) or (Lo < 0) then
      begin
        // Translate the byte index back to a character index for the diagnostic.
        var Prefix := TEncoding.UTF8.GetString(Input, 0, Index);
        raise EArgumentException.Create(InvalidPercent(S, Length(Prefix) + 1));
      end;
      B := Byte(16 * Hi + Lo);
      Inc(Index, 2);
    end
    else if PlusAsSpace and (B = Ord('+')) then
      B := 32;
    Output[N] := B;
    Inc(N);
    Inc(Index);
  end;
  Result := TEncoding.UTF8.GetString(Output, 0, N);
end;

function HttpHostText(const Host: string): string;
begin
  Result := Host;
  if Pos(':', Result) > 0 then
    Result := '[' + Result + ']';
end;

// Base64 without line breaks.
function Base64(const Bytes: TBytes): string;
const
  Alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
begin
  Result := '';
  var I := 0;
  while I < Length(Bytes) do
  begin
    var Count := Min(3, Length(Bytes) - I);
    var Group := Bytes[I] shl 16;
    if Count > 1 then
      Group := Group or (Bytes[I + 1] shl 8);
    if Count > 2 then
      Group := Group or Bytes[I + 2];
    Result := Result + Alphabet[(Group shr 18) and 63 + 1] + Alphabet[(Group shr 12) and 63 + 1];
    if Count > 1 then
      Result := Result + Alphabet[(Group shr 6) and 63 + 1]
    else
      Result := Result + '=';
    if Count > 2 then
      Result := Result + Alphabet[Group and 63 + 1]
    else
      Result := Result + '=';
    Inc(I, 3);
  end;
end;

function HttpBasicCredentials(const URI: TURI): string;
begin
  Result := 'Basic ' +
      Base64(
        TEncoding.UTF8.GetBytes(
          TURI.URLDecode(URI.UserName) + ':' +
              TURI.URLDecode(URI.Password)
        )
      );
end;
