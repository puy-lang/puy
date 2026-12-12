const
  // The longest name and value of a cookie together, the cookies kept for one domain and in all
  // (http.md 4.7); past a limit the oldest cookie goes.
  MaxCookieSize = 4096;
  MaxCookiesPerDomain = 50;
  MaxCookies = 3000;
  // The seconds since the UNIX epoch a TInstant can hold (about the years 1677 to 2262).
  MaxInstantSeconds: Int64 = 9223372036;

type
  TStoredCookie = class(TRefObject)
  public
    Cookie: TCookie;
    // The order the cookie was first stored in: kept when a cookie replaces it.
    Created: Int64;
  end;

  // The cookies of one domain (TCookie.Domain).
  TCookieDomain = class(TRefObject)
  public
    Items: TList<TStoredCookie>;
    constructor Create;
    destructor Destroy; override;
  end;

  // The cookies of a TCookieManager by their domains, so that storing and finding look only at
  // the domains of one host (but the check of RFC 6265bis 5.7, which also looks at the domains
  // below the new cookie's, looks at all of them).
  TCookieStore = class(TRefObject)
  public
    Domains: TDictionary<string, TCookieDomain>;
    Count: Integer;
    Next: Int64;
    constructor Create;
    destructor Destroy; override;
    function Find(const Domain: string): TCookieDomain;
    procedure RemoveAt(const Domain: string; Index: Integer);
    procedure RemoveExpired(const Domain: string);
    procedure RemoveAllExpired;
    procedure RemoveOldest(const Domain: string);
    procedure Add(const Entry: TStoredCookie);
    function All: TArray<TStoredCookie>;
  end;

function IsCookieSpace(C: Char): Boolean;
begin
  Result := (C = ' ') or (C = #9);
end;

// S without the spaces and tabs at its ends.
function CookieTrim(const S: string): string;
begin
  var First := 1;
  var Last := Length(S);
  while (First <= Last) and IsCookieSpace(S[First]) do
    Inc(First);
  while (Last >= First) and IsCookieSpace(S[Last]) do
    Dec(Last);
  Result := Copy(S, First, Last - First + 1);
end;

function IsCookieControl(C: Char): Boolean;
begin
  Result := ((C < ' ') and (C <> #9)) or (C = #127);
end;

// A name or value the Cookie header can carry: no control character and no `;` (nor `=` in a
// name), no space or tab at either end, and a name that is not empty.
function IsCookieText(const S: string; IsName: Boolean): Boolean;
begin
  if IsName and (S = '') then
    Exit(False);
  if (S <> '') and (IsCookieSpace(S[1]) or IsCookieSpace(S[Length(S)])) then
    Exit(False);
  for var C in S do
    if IsCookieControl(C) or (C = ';') or (IsName and (C = '=')) then
      Exit(False);
  Result := True;
end;

function IsValidCookie(const Cookie: TCookie): Boolean;
begin
  Result := IsCookieText(Cookie.Name, True) and IsCookieText(Cookie.Value, False) and
      (Length(Cookie.Name) + Length(Cookie.Value) <= MaxCookieSize);
end;

function InstantOfSeconds(Seconds: Int64): TInstant;
begin
  Result := TInstant.FromUnixSeconds(Max(-MaxInstantSeconds, Min(MaxInstantSeconds, Seconds)));
end;

// The delimiters between the tokens of a cookie date (RFC 6265 5.1.1).
function IsDateDelimiter(C: Char): Boolean;
begin
  Result := (C = #9) or ((C >= ' ') and (C <= '/')) or ((C >= ';') and (C <= '@')) or
      ((C >= '[') and (C <= '`')) or ((C >= '{') and (C <= '~'));
end;

function IsDigit(C: Char): Boolean;
begin
  Result := (C >= '0') and (C <= '9');
end;

// Reads 1 to Most digits of Token from At and moves At past them.
function ReadDigits(
  const Token: string;
  var At: Integer;
  Least, Most: Integer;
  out Value: Integer
): Boolean;
begin
  Value := 0;
  var Count := 0;
  while (At <= Length(Token)) and IsDigit(Token[At]) do
  begin
    Inc(Count);
    if Count > Most then
      Exit(False);
    Value := Value * 10 + Ord(Token[At]) - Ord('0');
    Inc(At);
  end;
  Result := Count >= Least;
end;

// Whether a token starts with Least to Most digits that are not followed by another digit.
function DigitToken(const Token: string; Least, Most: Integer; out Value: Integer): Boolean;
begin
  var At := 1;
  Result := ReadDigits(Token, At, Least, Most, Value);
end;

// hms-time: 1*2DIGIT ":" 1*2DIGIT ":" 1*2DIGIT, and then anything but a digit.
function TimeToken(const Token: string; out Hour, Minute, Second: Integer): Boolean;
begin
  var At := 1;
  Minute := 0;
  Second := 0;
  Result := ReadDigits(Token, At, 1, 2, Hour) and (At <= Length(Token)) and (Token[At] = ':');
  if not Result then
    Exit;
  Inc(At);
  Result := ReadDigits(Token, At, 1, 2, Minute) and (At <= Length(Token)) and (Token[At] = ':');
  if not Result then
    Exit;
  Inc(At);
  Result := ReadDigits(Token, At, 1, 2, Second);
end;

function MonthToken(const Token: string; out Month: Integer): Boolean;
const
  Names: array[1..12] of string = (
    'jan',
    'feb',
    'mar',
    'apr',
    'may',
    'jun',
    'jul',
    'aug',
    'sep',
    'oct',
    'nov',
    'dec'
  );
begin
  Month := 0;
  var Prefix := LowerCase(Copy(Token, 1, 3));
  for var I := 1 to 12 do
    if Prefix = Names[I] then
    begin
      Month := I;
      Exit(True);
    end;
  Result := False;
end;

// Days from 1970-01-01 to a date of the proleptic Gregorian calendar (Year 1 or later).
function DaysFromCivil(Year, Month, Day: Integer): Int64;
begin
  var Y := Year;
  if Month <= 2 then
    Dec(Y);
  var Era := Y div 400;
  var YearOfEra := Y - Era * 400;
  var ShiftedMonth := Month - 3;
  if Month <= 2 then
    ShiftedMonth := Month + 9;
  var DayOfYear := (153 * ShiftedMonth + 2) div 5 + Day - 1;
  var DayOfEra := YearOfEra * 365 + YearOfEra div 4 - YearOfEra div 100 + DayOfYear;
  Result := Int64(Era) * 146097 + DayOfEra - 719468;
end;

function DaysInMonth(Year, Month: Integer): Integer;
const
  Days: array[1..12] of Integer = (31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31);
begin
  Result := Days[Month];
  if (Month = 2) and ((Year mod 4 = 0) and ((Year mod 100 <> 0) or (Year mod 400 = 0))) then
    Result := 29;
end;

// A cookie date (RFC 6265 5.1.1: the first time, day of the month, month and year among the
// tokens, in any order) as seconds since the UNIX epoch.
function TryParseCookieDate(const Text: string; out Seconds: Int64): Boolean;
begin
  Seconds := 0;
  var HasTime := False;
  var HasDay := False;
  var HasMonth := False;
  var HasYear := False;
  var Hour := 0;
  var Minute := 0;
  var Second := 0;
  var Day := 0;
  var Month := 0;
  var Year := 0;
  var At := 1;
  while At <= Length(Text) do
  begin
    while (At <= Length(Text)) and IsDateDelimiter(Text[At]) do
      Inc(At);
    var Start := At;
    while (At <= Length(Text)) and not IsDateDelimiter(Text[At]) do
      Inc(At);
    if At = Start then
      Break;
    var Token := Copy(Text, Start, At - Start);
    var H: Integer;
    var M: Integer;
    var S: Integer;
    var N: Integer;
    if not HasTime and TimeToken(Token, H, M, S) then
    begin
      HasTime := True;
      Hour := H;
      Minute := M;
      Second := S;
    end
    else if not HasDay and DigitToken(Token, 1, 2, N) then
    begin
      HasDay := True;
      Day := N;
    end
    else if not HasMonth and MonthToken(Token, N) then
    begin
      HasMonth := True;
      Month := N;
    end
    else if not HasYear and DigitToken(Token, 2, 4, N) then
    begin
      HasYear := True;
      Year := N;
    end;
  end;
  if (Year >= 70) and (Year <= 99) then
    Year := Year + 1900
  else if (Year >= 0) and (Year <= 69) then
    Year := Year + 2000;
  if not (HasTime and HasDay and HasMonth and HasYear) or (Day < 1) or
      (Day > DaysInMonth(Year, Month)) or (Year < 1601) or (Hour > 23) or (Minute > 59) or
      (Second > 59) then
    Exit(False);
  Seconds := DaysFromCivil(Year, Month, Day) * 86400 + Hour * 3600 + Minute * 60 + Second;
  Result := True;
end;

// Max-Age: an optional `-` and digits (a value too large to count is as long as it can be).
function TryParseMaxAge(const Text: string; out Seconds: Int64): Boolean;
begin
  Seconds := 0;
  var At := 1;
  var Negative := (Text <> '') and (Text[1] = '-');
  if Negative then
    At := 2;
  if At > Length(Text) then
    Exit(False);
  for var I := At to Length(Text) do
  begin
    if not IsDigit(Text[I]) then
      Exit(False);
    if Seconds < MaxInstantSeconds then
      Seconds := Seconds * 10 + Ord(Text[I]) - Ord('0');
  end;
  if Negative then
    Seconds := -Seconds;
  Result := True;
end;

{ TCookie }

class function TCookie.TryParse(const SetCookie: string; out Cookie: TCookie): Boolean;
begin
  Cookie := Default(TCookie);
  var Parts := SetCookie.Split([';']);
  var Equals := Pos('=', Parts[0]);
  if Equals = 0 then
    Exit(False);
  Cookie.Name := CookieTrim(Copy(Parts[0], 1, Equals - 1));
  Cookie.Value := CookieTrim(Copy(Parts[0], Equals + 1, Length(Parts[0])));
  if not IsValidCookie(Cookie) then
    Exit(False);
  var HasMaxAge := False;
  var MaxAge: Int64 := 0;
  var HasExpires := False;
  var ExpiresAt: Int64 := 0;
  for var I := 1 to High(Parts) do
  begin
    var Name := CookieTrim(Parts[I]);
    var Value := '';
    var AttributeEquals := Pos('=', Parts[I]);
    if AttributeEquals > 0 then
    begin
      Name := CookieTrim(Copy(Parts[I], 1, AttributeEquals - 1));
      Value := CookieTrim(Copy(Parts[I], AttributeEquals + 1, Length(Parts[I])));
    end;
    Name := LowerCase(Name);
    var Seconds: Int64;
    if Name = 'expires' then
    begin
      if TryParseCookieDate(Value, Seconds) then
      begin
        HasExpires := True;
        ExpiresAt := Seconds;
      end;
    end
    else if Name = 'max-age' then
    begin
      if TryParseMaxAge(Value, Seconds) then
      begin
        HasMaxAge := True;
        MaxAge := Seconds;
      end;
    end
    else if Name = 'domain' then
    begin
      // An empty Domain is ignored; a leading dot is dropped.
      if Value <> '' then
      begin
        if Value[1] = '.' then
          Value := Copy(Value, 2, Length(Value));
        Cookie.Domain := LowerCase(Value);
      end;
    end
    else if Name = 'path' then
    begin
      if (Value <> '') and (Value[1] = '/') then
        Cookie.Path := Value
      else
        Cookie.Path := '';
    end
    else if Name = 'secure' then
      Cookie.Secure := True
    else if Name = 'httponly' then
      Cookie.HttpOnly := True
    else if Name = 'samesite' then
      Cookie.SameSite := Value;
  end;
  // Max-Age wins over Expires; 0 or less has expired.
  if HasMaxAge then
  begin
    Cookie.Persistent := True;
    if MaxAge <= 0 then
      Cookie.Expires := InstantOfSeconds(-MaxInstantSeconds)
    else
    begin
      var Current := TInstant.Now;
      if MaxAge >= MaxInstantSeconds - Current.ToUnixSeconds then
        Cookie.Expires := InstantOfSeconds(MaxInstantSeconds)
      else
        Cookie.Expires := Current.AddSeconds(MaxAge);
    end;
  end
  else if HasExpires then
  begin
    Cookie.Persistent := True;
    Cookie.Expires := InstantOfSeconds(ExpiresAt);
  end;
  Result := True;
end;

class function TCookie.Parse(const SetCookie: string): TCookie;
begin
  if not TryParse(SetCookie, Result) then
    raise EArgumentException.Create('`' + SetCookie + '` is not a valid Set-Cookie value');
end;

{ TCookieStore }

constructor TCookieDomain.Create;
begin
  inherited Create;
  Items := TList<TStoredCookie>.Create;
end;

destructor TCookieDomain.Destroy;
begin
  Items.Free;
  inherited Destroy;
end;

constructor TCookieStore.Create;
begin
  inherited Create;
  Domains := TDictionary<string, TCookieDomain>.Create;
end;

destructor TCookieStore.Destroy;
begin
  Domains.Free;
  inherited Destroy;
end;

function IsExpired(const Cookie: TCookie; const Current: TInstant): Boolean;
begin
  Result := Cookie.Persistent and (Cookie.Expires <= Current);
end;

function TCookieStore.Find(const Domain: string): TCookieDomain;
begin
  if not Domains.TryGetValue(Domain, Result) then
    Result := nil;
end;

procedure TCookieStore.RemoveAt(const Domain: string; Index: Integer);
begin
  var Entry := Find(Domain);
  Entry.Items.Delete(Index);
  Dec(Count);
  if Entry.Items.Count = 0 then
    Domains.Remove(Domain);
end;

procedure TCookieStore.RemoveExpired(const Domain: string);
begin
  var Entry := Find(Domain);
  if Entry = nil then
    Exit;
  var Current := TInstant.Now;
  for var I := Entry.Items.Count - 1 downto 0 do
    if IsExpired(Entry.Items[I].Cookie, Current) then
      RemoveAt(Domain, I);
end;

procedure TCookieStore.RemoveAllExpired;
begin
  for var Domain in Domains.Keys.ToArray do
    RemoveExpired(Domain);
end;

// Removes the cookie stored first, among those of Domain ('' for all).
procedure TCookieStore.RemoveOldest(const Domain: string);
begin
  var OldestDomain := '';
  var Oldest := -1;
  var OldestCreated: Int64 := 0;
  for var Pair in Domains do
    if (Domain = '') or (Pair.Key = Domain) then
      for var I := 0 to Pair.Value.Items.Count - 1 do
        if (Oldest = -1) or (Pair.Value.Items[I].Created < OldestCreated) then
        begin
          OldestDomain := Pair.Key;
          Oldest := I;
          OldestCreated := Pair.Value.Items[I].Created;
        end;
  if Oldest >= 0 then
    RemoveAt(OldestDomain, Oldest);
end;

procedure TCookieStore.Add(const Entry: TStoredCookie);
begin
  var Domain := Find(Entry.Cookie.Domain);
  if Domain = nil then
  begin
    Domain := TCookieDomain.Create;
    Domains.Add(Entry.Cookie.Domain, Domain);
  end;
  Domain.Items.Add(Entry);
  Inc(Count);
end;

// Every cookie in the order of storing (a replaced cookie in the place of the old one).
function TCookieStore.All: TArray<TStoredCookie>;
begin
  Result := nil;
  for var Entry in Domains.Values do
    Result := Result + Entry.Items.ToArray;
  TArray.Sort<TStoredCookie>(
    Result,
    TComparer<TStoredCookie>.Construct(
      function(const A, B: TStoredCookie): Integer
      begin
        Result := CompareValue(A.Created, B.Created);
      end
    )
  );
end;

// Whether Host is an IP address (TURI keeps an IPv6 address without its brackets). The address
// itself is not needed.
{$WARN unused-variable OFF}
function IsIPAddressHost(const Host: string): Boolean;
begin
  var Address: TIPAddress;
  Result := TIPAddress.TryParse(Host, Address);
end;
{$WARN unused-variable DEFAULT}

// RFC 6265 5.1.3: the host is the domain, or a name under it (not an IP address).
function DomainMatches(const Host, Domain: string): Boolean;
begin
  if Host = Domain then
    Exit(True);
  Result := (Length(Host) > Length(Domain)) and
      (Copy(Host, Length(Host) - Length(Domain), Length(Domain) + 1) = '.' + Domain) and
      not IsIPAddressHost(Host);
end;

// RFC 6265 5.1.4: the request path is the cookie path or under it.
function PathMatches(const RequestPath, CookiePath: string): Boolean;
begin
  if RequestPath = CookiePath then
    Exit(True);
  if (Length(RequestPath) <= Length(CookiePath)) or
      (Copy(RequestPath, 1, Length(CookiePath)) <> CookiePath) then
    Exit(False);
  Result := (CookiePath[Length(CookiePath)] = '/') or (RequestPath[Length(CookiePath) + 1] = '/');
end;

function RequestPathOf(const URI: TURI): string;
begin
  Result := URI.Path;
  if Result = '' then
    Result := '/';
end;

// RFC 6265 5.1.4: the directory of the request path.
function DefaultCookiePath(const URI: TURI): string;
begin
  var Path := URI.Path;
  if (Path = '') or (Path[1] <> '/') then
    Exit('/');
  var Slash := Length(Path);
  while Path[Slash] <> '/' do
    Dec(Slash);
  if Slash = 1 then
    Exit('/');
  Result := Copy(Path, 1, Slash - 1);
end;

{ TCookieManager }

constructor TCookieManager.Create;
begin
  inherited Create;
  FStore := TCookieStore.Create;
end;

// The domains whose cookies may go to Host: the host, and the domains above a host name.
function CandidateDomains(const Host: string): TArray<string>;
begin
  Result := [Host];
  if IsIPAddressHost(Host) then
    Exit;
  for var I := 1 to Length(Host) - 1 do
    if Host[I] = '.' then
      Result := Result + [Copy(Host, I + 1, Length(Host))];
end;

// Stores Cookie set by a response from URI (RFC 6265 5.3), or drops it.
procedure TCookieManager.Store(const URI: TURI; const Cookie: TCookie);
begin
  if not IsValidCookie(Cookie) then
    Exit;
  var Store := TCookieStore(FStore);
  var Secure := URI.Scheme = 'https';
  // Only a secure origin sets a Secure cookie (RFC 6265bis 5.7).
  if Cookie.Secure and not Secure then
    Exit;
  var Kept := Cookie;
  var Host := LowerCase(URI.Host);
  var Domain := LowerCase(Cookie.Domain);
  if (Domain <> '') and (Domain[1] = '.') then
    Domain := Copy(Domain, 2, Length(Domain));
  if Domain = '' then
  begin
    Kept.HostOnly := True;
    Kept.Domain := Host;
  end
  else if IsIPAddressHost(Host) then
  begin
    // An IP address takes no Domain but itself.
    if Domain <> Host then
      Exit;
    Kept.HostOnly := True;
    Kept.Domain := Host;
  end
  else
  begin
    if not DomainMatches(Host, Domain) then
      Exit;
    Kept.HostOnly := False;
    Kept.Domain := Domain;
  end;
  if (Kept.Path = '') or (Kept.Path[1] <> '/') then
    Kept.Path := DefaultCookiePath(URI);
  if not Kept.Persistent then
    Kept.Expires := Default(TInstant);
  // An insecure origin does not replace a Secure cookie (RFC 6265bis 5.7). The domains below
  // Kept.Domain cannot be listed from it, so every domain is looked at.
  if not Secure then
    for var Pair in Store.Domains do
      if DomainMatches(Pair.Key, Kept.Domain) or DomainMatches(Kept.Domain, Pair.Key) then
        for var Stored in Pair.Value.Items do
          if Stored.Cookie.Secure and (Stored.Cookie.Name = Kept.Name) and
              PathMatches(Kept.Path, Stored.Cookie.Path) then
            Exit;
  var Created: Int64 := -1;
  var Same := Store.Find(Kept.Domain);
  if Same <> nil then
    for var I := 0 to Same.Items.Count - 1 do
      if (Same.Items[I].Cookie.Name = Kept.Name) and (Same.Items[I].Cookie.Path = Kept.Path) then
      begin
        Created := Same.Items[I].Created;
        Store.RemoveAt(Kept.Domain, I);
        Break;
      end;
  // A cookie that has expired deletes the one it replaces.
  if IsExpired(Kept, TInstant.Now) then
    Exit;
  if Created = -1 then
  begin
    Created := Store.Next;
    Inc(Store.Next);
  end;
  var Entry := TStoredCookie.Create;
  Entry.Cookie := Kept;
  Entry.Created := Created;
  Store.Add(Entry);
  Store.RemoveExpired(Kept.Domain);
  Same := Store.Find(Kept.Domain);
  if (Same <> nil) and (Same.Items.Count > MaxCookiesPerDomain) then
    Store.RemoveOldest(Kept.Domain);
  if Store.Count > MaxCookies then
  begin
    Store.RemoveAllExpired;
    if Store.Count > MaxCookies then
      Store.RemoveOldest('');
  end;
end;

procedure TCookieManager.StoreResponse(const URI: TURI; const SetCookies: TArray<string>);
begin
  for var Text in SetCookies do
  begin
    var Cookie: TCookie;
    if TCookie.TryParse(Text, Cookie) then
      Store(URI, Cookie);
  end;
end;

// The cookies a request to URI sends, longer paths first, then in the order they were stored
// (RFC 6265 5.4).
function TCookieManager.Matching(const URI: TURI): TArray<TCookie>;
begin
  var Store := TCookieStore(FStore);
  var Host := LowerCase(URI.Host);
  var Path := RequestPathOf(URI);
  var Secure := URI.Scheme = 'https';
  var Found: TArray<TStoredCookie> := nil;
  for var Domain in CandidateDomains(Host) do
  begin
    Store.RemoveExpired(Domain);
    var Entry := Store.Find(Domain);
    if Entry <> nil then
      for var Stored in Entry.Items do
        if (not Stored.Cookie.HostOnly or (Host = Domain)) and
            PathMatches(Path, Stored.Cookie.Path) and
            (Secure or not Stored.Cookie.Secure) then
          Found := Found + [Stored];
  end;
  TArray.Sort<TStoredCookie>(
    Found,
    TComparer<TStoredCookie>.Construct(
      function(const A, B: TStoredCookie): Integer
      begin
        Result := CompareValue(Length(B.Cookie.Path), Length(A.Cookie.Path));
        if Result = 0 then
          Result := CompareValue(A.Created, B.Created);
      end
    )
  );
  SetLength(Result, Length(Found));
  for var I := 0 to High(Found) do
    Result[I] := Found[I].Cookie;
end;

function TCookieManager.HeaderFor(const URI: TURI): string;
begin
  Result := '';
  for var Cookie in Matching(URI) do
  begin
    if Result <> '' then
      Result := Result + '; ';
    Result := Result + Cookie.Name + '=' + Cookie.Value;
  end;
end;

procedure TCookieManager.SetCookies(const URL: string; const Cookies: TArray<TCookie>);
begin
  var URI := ParseTarget(URL);
  for var Cookie in Cookies do
    Store(URI, Cookie);
end;

function TCookieManager.Cookies(const URL: string): TArray<TCookie>;
begin
  Result := Matching(ParseTarget(URL));
end;

function TCookieManager.AllCookies: TArray<TCookie>;
begin
  var Store := TCookieStore(FStore);
  Store.RemoveAllExpired;
  var Sorted := Store.All;
  SetLength(Result, Length(Sorted));
  for var I := 0 to High(Sorted) do
    Result[I] := Sorted[I].Cookie;
end;

function TCookieManager.Delete(const Name, Domain, Path: string): Boolean;
begin
  var Store := TCookieStore(FStore);
  var Wanted := LowerCase(Domain);
  if (Wanted <> '') and (Wanted[1] = '.') then
    Wanted := Copy(Wanted, 2, Length(Wanted));
  var Entry := Store.Find(Wanted);
  if Entry <> nil then
    for var I := 0 to Entry.Items.Count - 1 do
      if (Entry.Items[I].Cookie.Name = Name) and (Entry.Items[I].Cookie.Path = Path) then
      begin
        Store.RemoveAt(Wanted, I);
        Exit(True);
      end;
  Result := False;
end;

procedure TCookieManager.Clear;
begin
  var Store := TCookieStore(FStore);
  Store.Domains.Clear;
  Store.Count := 0;
end;
