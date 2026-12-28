const
  // The classes of the characters of a name (TSerialRules.ConvertName): the ASCII uppercase
  // letters, the ASCII digits, and every other character, which counts as a lowercase letter.
  SerialOther = 0;
  SerialUpper = 1;
  SerialDigit = 2;
  // The fields of a type entry RttiTypeField reads (docs/spec/bytecode.md 2.24): the kind, and
  // the type an ordinal type is made from (a set's element type for a set); and the most steps
  // OrdinalRoot follows it
  SerialFieldOrdKind = 0;
  SerialFieldOrdBase = 8;
  SerialOrdRootSteps = 16;

function SerialCharClass(C: Char): Integer;
begin
  if (C >= 'A') and (C <= 'Z') then
    Result := SerialUpper
  else if (C >= '0') and (C <= '9') then
    Result := SerialDigit
  else
    Result := SerialOther;
end;

// The words of Name: _ separates words, and a word ends before an uppercase letter that follows
// a lowercase letter or a digit, and before the last of two or more uppercase letters followed
// by a lowercase letter (unless that is one s ending the word: IDs, URLs).
function SerialSplitWords(const Name: string): TArray<string>;
begin
  var Count := 0;
  SetLength(Result, 0);
  var I := 1;
  while I <= Length(Name) do
  begin
    if Name[I] = '_' then
    begin
      Inc(I);
      Continue;
    end;
    var SegmentEnd := I;
    while (SegmentEnd <= Length(Name)) and (Name[SegmentEnd] <> '_') do
      Inc(SegmentEnd);
    var Start := I;
    for var J := I + 1 to SegmentEnd - 1 do
    begin
      var Current := SerialCharClass(Name[J]);
      var Previous := SerialCharClass(Name[J - 1]);
      var Boundary := 0;
      if (Current = SerialUpper) and (Previous <> SerialUpper) then
        Boundary := J
      else if (Current = SerialOther) and (Previous = SerialUpper) and (J - 2 >= Start) and
          (SerialCharClass(Name[J - 2]) = SerialUpper) then
      begin
        var PluralEnd := (Name[J] = 's') and
            ((J + 1 = SegmentEnd) or (SerialCharClass(Name[J + 1]) <> SerialOther));
        if not PluralEnd then
          Boundary := J - 1;
      end;
      if Boundary > 0 then
      begin
        SetLength(Result, Count + 1);
        Result[Count] := Copy(Name, Start, Boundary - Start);
        Inc(Count);
        Start := Boundary;
      end;
    end;
    SetLength(Result, Count + 1);
    Result[Count] := Copy(Name, Start, SegmentEnd - Start);
    Inc(Count);
    I := SegmentEnd;
  end;
end;

function SerialAsciiLower(const S: string): string;
begin
  Result := S;
  for var I := 1 to Length(Result) do
    if (Result[I] >= 'A') and (Result[I] <= 'Z') then
      Result[I] := Chr(Ord(Result[I]) + 32);
end;

function SerialAsciiUpper(const S: string): string;
begin
  Result := S;
  for var I := 1 to Length(Result) do
    if (Result[I] >= 'a') and (Result[I] <= 'z') then
      Result[I] := Chr(Ord(Result[I]) - 32);
end;

class function TSerialRules.ConvertName(const Name: string; Naming: TSerialNaming): string;
begin
  if Naming = TSerialNaming.snAsDeclared then
    Exit(Name);
  var Words := SerialSplitWords(Name);
  Result := '';
  for var I := 0 to High(Words) do
  begin
    var Word := SerialAsciiLower(Words[I]);
    case Naming of
      TSerialNaming.snCamelCase:
        if I > 0 then
          Word := SerialAsciiUpper(Copy(Word, 1, 1)) + Copy(Word, 2, Length(Word) - 1);
      TSerialNaming.snSnakeCase:
        if I > 0 then
          Word := '_' + Word;
      TSerialNaming.snKebabCase:
        if I > 0 then
          Word := '-' + Word;
      TSerialNaming.snUpperSnakeCase:
      begin
        Word := SerialAsciiUpper(Word);
        if I > 0 then
          Word := '_' + Word;
      end;
    end;
    Result := Result + Word;
  end;
end;

// Whether Text has the form of a JSON integer: -?(0|[1-9][0-9]*).
function SerialIsIntegerText(const Text: string): Boolean;
begin
  var First := 1;
  if (Text <> '') and (Text[1] = '-') then
    First := 2;
  if First > Length(Text) then
    Exit(False);
  if (Text[First] = '0') and (Length(Text) > First) then
    Exit(False);
  for var I := First to Length(Text) do
    if (Text[I] < '0') or (Text[I] > '9') then
      Exit(False);
  Result := True;
end;

// The value of Text in the form of a JSON integer (SerialIsIntegerText): its sign and
// magnitude; False when it is not in that form or the magnitude does not fit in UInt64.
function SerialTryParseInteger(
  const Text: string;
  out Negative: Boolean;
  out Magnitude: UInt64
): Boolean;
begin
  Negative := False;
  Magnitude := 0;
  if not SerialIsIntegerText(Text) then
    Exit(False);
  var First := 1;
  if Text[1] = '-' then
  begin
    Negative := True;
    First := 2;
  end;
  for var I := First to Length(Text) do
  begin
    var Digit := UInt64(Ord(Text[I]) - Ord('0'));
    if Magnitude > (High(UInt64) - Digit) div 10 then
      Exit(False);
    Magnitude := Magnitude * 10 + Digit;
  end;
  Result := True;
end;

// Whether Text is a number in the form of JSON: -?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?
function SerialIsNumberText(const Text: string): Boolean;
begin
  var I := 1;
  var N := Length(Text);
  if (I <= N) and (Text[I] = '-') then
    Inc(I);
  var Start := I;
  while (I <= N) and (Text[I] >= '0') and (Text[I] <= '9') do
    Inc(I);
  if I = Start then
    Exit(False);
  // JSON allows no leading zero before other digits of the integer part
  if (I - Start > 1) and (Text[Start] = '0') then
    Exit(False);
  if (I <= N) and (Text[I] = '.') then
  begin
    Inc(I);
    Start := I;
    while (I <= N) and (Text[I] >= '0') and (Text[I] <= '9') do
      Inc(I);
    if I = Start then
      Exit(False);
  end;
  if (I <= N) and ((Text[I] = 'e') or (Text[I] = 'E')) then
  begin
    Inc(I);
    if (I <= N) and ((Text[I] = '+') or (Text[I] = '-')) then
      Inc(I);
    Start := I;
    while (I <= N) and (Text[I] >= '0') and (Text[I] <= '9') do
      Inc(I);
    if I = Start then
      Exit(False);
  end;
  Result := I > N;
end;

class function TSerialRules.TryDecimalToCurrency(
  const S: string;
  AllowLeadingZeros: Boolean;
  out V: Currency
): Boolean;
begin
  if AllowLeadingZeros then
    Result := TryStrToCurr(S, V, [TCurrConvertOption.ccLeadingZeros])
  else
    Result := TryStrToCurr(S, V);
end;

class function TSerialRules.TryFloatToCurrency(
  D: Double;
  out V: Currency;
  out InRange: Boolean
): Boolean;
begin
  V := 0;
  InRange := not IsNan(D) and not IsInfinite(D) and (Abs(D) < 922337203685477.5807);
  if not InRange then
    Exit(False);
  var C: Currency := D;
  if Double(C) <> D then
    Exit(False);
  V := C;
  Result := True;
end;

class function TSerialRules.SingleToDouble(V: Single): Double;
begin
  if IsNan(V) or IsInfinite(V) then
    Result := V
  else
    Result := StrToFloat(FloatToStr(V));
end;

// A Double distinguishes all four-decimal values only below 2^39 in magnitude.
// The writer reports the same error whether or not D is in range.
{$WARN unused-variable OFF}
class function TSerialRules.TryCurrencyToFloat(V: Currency; out D: Double): Boolean;
begin
  D := V;
  var Back: Currency := 0;
  var InRange: Boolean;
  Result := TryFloatToCurrency(D, Back, InRange) and (Back = V);
end;
{$WARN unused-variable DEFAULT}

class function TSerialRules.IsDepthMessage(const Message: string): Boolean;
begin
  Result := Pos('maximum nesting depth of ', Message) = 1;
end;

// N in decimal with zeros before it up to Width digits (N >= 0).
function SerialPad(N: Int64; Width: Integer): string;
begin
  Result := IntToStr(N);
  while Length(Result) < Width do
    Result := '0' + Result;
end;

function SerialDateTimeRangeMessage(V: TDateTime): string;
begin
  Result := FloatToStr(V) + ' is out of range for `TDateTime`';
end;

// The text of TSerialRules.DateTimeToString (TDateTime's ToString of System.SysUtils); False
// outside the years 1 to 9999.
function SerialTryDateTimeText(V: TDateTime; out S: string): Boolean;
begin
  S := '';
  try
    S := V.ToString;
  except
    on ERangeError do
      Exit(False);
  end;
  Result := True;
end;

class function TSerialRules.DateTimeToString(V: TDateTime): string;
begin
  if not SerialTryDateTimeText(V, Result) then
    SerialFail(TSerialErrorKind.sekOutOfRange, '', SerialDateTimeRangeMessage(V));
end;

// The number of Count digits of S at Index (False when one is not a digit or S is too short).
function SerialTryDigits(const S: string; Index, Count: Integer; out N: Integer): Boolean;
begin
  N := 0;
  if Index + Count - 1 > Length(S) then
    Exit(False);
  for var I := Index to Index + Count - 1 do
  begin
    if (S[I] < '0') or (S[I] > '9') then
      Exit(False);
    N := N * 10 + Ord(S[I]) - Ord('0');
  end;
  Result := True;
end;

class function TSerialRules.TryStringToDateTime(const S: string; out V: TDateTime): Boolean;
var
  Year, Month, Day, Hour, Minute, Second, Millisecond: Integer;
begin
  V := 0;
  Hour := 0;
  Minute := 0;
  Second := 0;
  Millisecond := 0;
  if not (SerialTryDigits(S, 1, 4, Year) and (Length(S) >= 10) and (S[5] = '-') and
      SerialTryDigits(S, 6, 2, Month) and (S[8] = '-') and SerialTryDigits(S, 9, 2, Day)) then
    Exit(False);
  var I := 11;
  if Length(S) > 10 then
  begin
    if not ((S[11] = 'T') and SerialTryDigits(S, 12, 2, Hour) and (Length(S) >= 16) and
        (S[14] = ':') and SerialTryDigits(S, 15, 2, Minute)) then
      Exit(False);
    I := 17;
    if (I <= Length(S)) and (S[I] = ':') then
    begin
      if not SerialTryDigits(S, I + 1, 2, Second) then
        Exit(False);
      I := I + 3;
      if (I <= Length(S)) and (S[I] = '.') then
      begin
        var Digits := 0;
        Inc(I);
        while (I <= Length(S)) and (S[I] >= '0') and (S[I] <= '9') do
        begin
          if Digits < 3 then
            Millisecond := Millisecond * 10 + Ord(S[I]) - Ord('0');
          Inc(Digits);
          Inc(I);
        end;
        if (Digits = 0) or (Digits > 9) then
          Exit(False);
        while Digits < 3 do
        begin
          Millisecond := Millisecond * 10;
          Inc(Digits);
        end;
      end;
    end;
  end;
  if I <= Length(S) then
    Exit(False);
  if (Year < 1) or (Month > 12) or (Day > 31) or (Hour > 23) or (Minute > 59) or (Second > 59) then
    Exit(False);
  Result := TryEncodeDateTime(Year, Month, Day, Hour, Minute, Second, Millisecond, V);
end;

class function TSerialRules.TimeSpanToString(const V: TTimeSpan): string;
begin
  var Ticks := V.Ticks;
  if Ticks = 0 then
    Exit('PT0S');
  var Magnitude: UInt64;
  if Ticks < 0 then
    Magnitude := UInt64(-(Ticks + 1)) + 1
  else
    Magnitude := UInt64(Ticks);
  var Days := Magnitude div UInt64(TTimeSpan.TicksPerDay);
  var TimeOfDay := Magnitude mod UInt64(TTimeSpan.TicksPerDay);
  var Rest := TimeOfDay;
  var Hours := Rest div UInt64(TTimeSpan.TicksPerHour);
  Rest := Rest mod UInt64(TTimeSpan.TicksPerHour);
  var Minutes := Rest div UInt64(TTimeSpan.TicksPerMinute);
  Rest := Rest mod UInt64(TTimeSpan.TicksPerMinute);
  var Seconds := Rest div UInt64(TTimeSpan.TicksPerSecond);
  var Fraction := Rest mod UInt64(TTimeSpan.TicksPerSecond);
  Result := 'P';
  if Ticks < 0 then
    Result := '-P';
  if Days <> 0 then
    Result := Result + IntToStr(Days) + 'D';
  if TimeOfDay = 0 then
    Exit;
  Result := Result + 'T';
  if Hours <> 0 then
    Result := Result + IntToStr(Hours) + 'H';
  if Minutes <> 0 then
    Result := Result + IntToStr(Minutes) + 'M';
  if (Seconds <> 0) or (Fraction <> 0) then
  begin
    Result := Result + IntToStr(Seconds);
    if Fraction <> 0 then
    begin
      var Digits := SerialPad(Int64(Fraction), 7);
      while Digits[Length(Digits)] = '0' do
        Delete(Digits, Length(Digits), 1);
      Result := Result + '.' + Digits;
    end;
    Result := Result + 'S';
  end;
end;

class function TSerialRules.TryStringToTimeSpan(const S: string; out V: TTimeSpan): Boolean;
begin
  V := TTimeSpan.Zero;
  var Negative := (S <> '') and (S[1] = '-');
  var I := 1;
  if Negative then
    Inc(I);
  if (I > Length(S)) or (S[I] <> 'P') then
    Exit(False);
  Inc(I);
  // The magnitude may reach 2^63 for a negative duration
  var Limit := UInt64(High(Int64));
  if Negative then
    Limit := Limit + 1;
  var Total: UInt64 := 0;
  var Parts := 0;
  // Before T only D (once); after T the parts H, M and S, each after the ones before it
  var AfterT := False;
  var TimeParts := 0;
  var NextUnit := 0;
  var Units: string := 'DHMS';
  while I <= Length(S) do
  begin
    if S[I] = 'T' then
    begin
      if AfterT then
        Exit(False);
      AfterT := True;
      NextUnit := 1;
      Inc(I);
      Continue;
    end;
    if (S[I] < '0') or (S[I] > '9') then
      Exit(False);
    var Number: UInt64 := 0;
    while (I <= Length(S)) and (S[I] >= '0') and (S[I] <= '9') do
    begin
      var Digit := UInt64(Ord(S[I]) - Ord('0'));
      if Number > (Limit - Digit) div 10 then
        Exit(False);
      Number := Number * 10 + Digit;
      Inc(I);
    end;
    var Fraction: UInt64 := 0;
    var HasFraction := (I <= Length(S)) and (S[I] = '.');
    if HasFraction then
    begin
      Inc(I);
      var Digits := 0;
      while (I <= Length(S)) and (S[I] >= '0') and (S[I] <= '9') do
      begin
        if Digits = 7 then
          Exit(False);
        Fraction := Fraction * 10 + UInt64(Ord(S[I]) - Ord('0'));
        Inc(Digits);
        Inc(I);
      end;
      if Digits = 0 then
        Exit(False);
      while Digits < 7 do
      begin
        Fraction := Fraction * 10;
        Inc(Digits);
      end;
    end;
    if I > Length(S) then
      Exit(False);
    var UnitIndex := Pos(S[I], Units) - 1;
    Inc(I);
    if (UnitIndex < NextUnit) or (AfterT <> (UnitIndex > 0)) then
      Exit(False);
    NextUnit := UnitIndex + 1;
    if HasFraction and (UnitIndex <> 3) then
      Exit(False);
    var Factor: UInt64;
    case UnitIndex of
      0: Factor := UInt64(TTimeSpan.TicksPerDay);
      1: Factor := UInt64(TTimeSpan.TicksPerHour);
      2: Factor := UInt64(TTimeSpan.TicksPerMinute);
    else
      Factor := UInt64(TTimeSpan.TicksPerSecond);
    end;
    if Number > Limit div Factor then
      Exit(False);
    var Amount := Number * Factor;
    if Amount > Limit - Fraction then
      Exit(False);
    Amount := Amount + Fraction;
    if Total > Limit - Amount then
      Exit(False);
    Total := Total + Amount;
    Inc(Parts);
    if AfterT then
      Inc(TimeParts);
  end;
  if (Parts = 0) or (AfterT and (TimeParts = 0)) then
    Exit(False);
  if Negative then
  begin
    if Total = UInt64(High(Int64)) + 1 then
      V := TTimeSpan.Create(Low(Int64))
    else
      V := TTimeSpan.Create(-Int64(Total));
  end
  else
    V := TTimeSpan.Create(Int64(Total));
  Result := True;
end;

class function TSerialRules.GuidToString(const V: TGUID): string;
begin
  // ToString writes {…} in uppercase
  Result := LowerCase(Copy(V.ToString, 2, 36));
end;

class function TSerialRules.TryStringToGuid(const S: string; out V: TGUID): Boolean;
begin
  if (S <> '') and (S[1] = '{') then
    Result := TGUID.TryParse(S, V)
  else
    Result := TGUID.TryParse('{' + S + '}', V);
end;

class function TSerialRules.IsDefault<T>(const V: T): Boolean;
begin
  Result := KeyEquals<T>(V, Default(T));
end;

class function TSerialRules.OrdinalRoot(P: PTypeInfo): PTypeInfo;
begin
  Result := P;
  // The base of a set type is its element type, not a type it is made from
  if RttiTypeField(P, SerialFieldOrdKind, 0) = Ord(TTypeKind.tkSet) then
    Exit;
  for var I := 1 to SerialOrdRootSteps do
  begin
    var Base := RttiTypeField(Result, SerialFieldOrdBase, 0);
    if Base = 0 then
      Break;
    Result := TypeInfoOfNumber(Integer(Base));
  end;
end;
