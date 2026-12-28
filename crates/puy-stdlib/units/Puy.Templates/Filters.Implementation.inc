// The built-in filters (docs/spec/stdlib/Puy.Templates/README.md chapter 5).

type
  TTplFilter = (
    tfAdd,
    tfCapFirst,
    tfCut,
    tfDate,
    tfDefault,
    tfDefaultIfNone,
    tfDictSort,
    tfDictSortReversed,
    tfDivisibleBy,
    tfEscape,
    tfEscapeJs,
    tfFirst,
    tfFloatFormat,
    tfForceEscape,
    tfJoin,
    tfJsonScript,
    tfLast,
    tfLength,
    tfLineBreaks,
    tfLineBreaksBr,
    tfLower,
    tfMarkdown,
    tfPluralize,
    tfSafe,
    tfSafeSeq,
    tfSlice,
    tfStripTags,
    tfTime,
    tfTitle,
    tfTruncateChars,
    tfTruncateWords,
    tfUpper,
    tfUrlEncode,
    tfWordCount,
    tfYesNo
  );

const
  // The names, in the order of TTplFilter.
  TplFilterNames: array[TTplFilter] of string = (
    'add',
    'capfirst',
    'cut',
    'date',
    'default',
    'default_if_none',
    'dictsort',
    'dictsortreversed',
    'divisibleby',
    'escape',
    'escapejs',
    'first',
    'floatformat',
    'force_escape',
    'join',
    'json_script',
    'last',
    'length',
    'linebreaks',
    'linebreaksbr',
    'lower',
    'markdown',
    'pluralize',
    'safe',
    'safeseq',
    'slice',
    'striptags',
    'time',
    'title',
    'truncatechars',
    'truncatewords',
    'upper',
    'urlencode',
    'wordcount',
    'yesno'
  );

  // The filters that need an argument, and those that can have one.
  TplArgRequired = [
    TTplFilter.tfAdd,
    TTplFilter.tfCut,
    TTplFilter.tfDefault,
    TTplFilter.tfDefaultIfNone,
    TTplFilter.tfDictSort,
    TTplFilter.tfDictSortReversed,
    TTplFilter.tfDivisibleBy,
    TTplFilter.tfJoin,
    TTplFilter.tfSlice,
    TTplFilter.tfTruncateChars,
    TTplFilter.tfTruncateWords
  ];
  TplArgOptional = [
    TTplFilter.tfDate,
    TTplFilter.tfFloatFormat,
    TTplFilter.tfJsonScript,
    TTplFilter.tfPluralize,
    TTplFilter.tfTime,
    TTplFilter.tfUrlEncode,
    TTplFilter.tfYesNo
  ];

// ----- Numbers -----

// The integer V holds or spells.
function TplIntOf(const V: TValue; out N: Int64): Boolean;
begin
  if TplTryInt(V, N) then
    Exit(True);
  Result := TplIsText(V) and TplReadInt64(Trim(TplToText(V)), N);
end;

// Splits a decimal number, maybe with an exponent, into its sign and digits; the point is before
// Digits[Point] (0-based). False when S is not one, or the exponent is unreasonable.
function TplDecimal(
  const S: string;
  out Negative: Boolean;
  out Digits: string;
  out Point: Integer
): Boolean;
begin
  Negative := False;
  Digits := '';
  Point := -1;
  var I := 1;
  if (S <> '') and ((S[1] = '-') or (S[1] = '+')) then
  begin
    Negative := S[1] = '-';
    I := 2;
  end;
  while I <= Length(S) do
  begin
    if (S[I] >= '0') and (S[I] <= '9') then
      Digits := Digits + S[I]
    else if (S[I] = '.') and (Point < 0) then
      Point := Length(Digits)
    else
      Break;
    Inc(I);
  end;
  if Digits = '' then
    Exit(False);
  if Point < 0 then
    Point := Length(Digits);
  if I <= Length(S) then
  begin
    var Exponent := 0;
    if ((S[I] <> 'e') and (S[I] <> 'E')) or not TryStrToInt(S.Substring(I), Exponent) or
        (Exponent > 400) or (Exponent < -400) then
      Exit(False);
    Point := Point + Exponent;
    if Point < 0 then
    begin
      Digits := StringOfChar('0', -Point) + Digits;
      Point := 0;
    end
    else if Point > Length(Digits) then
      Digits := Digits + StringOfChar('0', Point - Length(Digits));
  end;
  Result := True;
end;

// Rounds Digits to Places digits after the point, half away from zero.
procedure TplRound(var Digits: string; var Point: Integer; Places: Integer);
begin
  var Want := Point + Places;
  if Want >= Length(Digits) then
  begin
    Digits := Digits + StringOfChar('0', Want - Length(Digits));
    Exit;
  end;
  var Up := Digits[Want + 1] >= '5';
  Digits := Copy(Digits, 1, Want);
  var I := Want;
  while Up and (I >= 1) do
  begin
    if Digits[I] = '9' then
      Digits[I] := '0'
    else
    begin
      Digits[I] := Char(Ord(Digits[I]) + 1);
      Up := False;
    end;
    Dec(I);
  end;
  if Up then
  begin
    Digits := '1' + Digits;
    Inc(Point);
  end;
end;

const
  TplMaxPlaces = 200;

function TplFloatFormat(const V: TValue; HasArg: Boolean; const Arg: TValue): TValue;
begin
  var Negative := False;
  var Digits := '';
  var Point := 0;
  if TplIsDateTime(V) or not TplDecimal(Trim(TplToText(V)), Negative, Digits, Point) then
    Exit('');
  var Spec := '-1';
  if HasArg then
    Spec := TplToText(Arg);
  var Grouping := False;
  while Spec.EndsWith('g') or Spec.EndsWith('u') do
  begin
    Grouping := Grouping or Spec.EndsWith('g');
    Spec := Copy(Spec, 1, Length(Spec) - 1);
  end;
  if Spec = '' then
    Spec := '-1';
  var Places := 0;
  if not TryStrToInt(Spec, Places) or (Places > TplMaxPlaces) or (Places < -TplMaxPlaces) then
    Exit(V);
  if Places < 0 then
  begin
    Places := -Places;
    // A whole number is written without a fraction
    if Trim(Digits.Substring(Point)).Trim(['0']) = '' then
      Places := 0;
  end;
  TplRound(Digits, Point, Places);
  var Whole := Copy(Digits, 1, Point).TrimLeft(['0']);
  if Whole = '' then
    Whole := '0';
  var Fraction := Digits.Substring(Point);
  if (Whole + Fraction).Trim(['0']) = '' then
    Negative := False;
  if Grouping then
  begin
    var At := Length(Whole) - 3;
    while At > 0 do
    begin
      Insert(',', Whole, At + 1);
      Dec(At, 3);
    end;
  end;
  if Fraction <> '' then
    Whole := Whole + '.' + Fraction;
  if Negative then
    Whole := '-' + Whole;
  Result := Whole;
end;

// ----- Dates -----

function TplTwo(N: Integer): string;
begin
  Result := IntToStr(N);
  if N < 10 then
    Result := '0' + Result;
end;

const
  TplMonths: array[1..12] of string = (
    'January',
    'February',
    'March',
    'April',
    'May',
    'June',
    'July',
    'August',
    'September',
    'October',
    'November',
    'December'
  );
  // The abbreviations of `N`
  TplPressMonths: array[1..12] of string = (
    'Jan.',
    'Feb.',
    'March',
    'April',
    'May',
    'June',
    'July',
    'Aug.',
    'Sept.',
    'Oct.',
    'Nov.',
    'Dec.'
  );
  TplDays: array[1..7] of string = (
    'Sunday',
    'Monday',
    'Tuesday',
    'Wednesday',
    'Thursday',
    'Friday',
    'Saturday'
  );

// The number of the ISO 8601 week of a date, and the year the week belongs to.
function TplIsoWeek(const D: TDateTime; out Year: Integer): Integer;
begin
  // The week belongs to the year of its Thursday
  var Thursday: TDateTime := Trunc(D) - (DayOfWeek(D) + 5) mod 7 + 3;
  Year := Thursday.Year;
  Result := (Thursday.DayOfYear - 1) div 7 + 1;
end;

function TplDateLetter(C: Char; const D: TDateTime): string;
var
  Y, M, Day, H, N, S, Ms: Word;
begin
  DecodeDate(D, Y, M, Day);
  DecodeTime(D, H, N, S, Ms);
  var Hour12 := (H + 11) mod 12 + 1;
  var Suffix := 'a.m.';
  if H >= 12 then
    Suffix := 'p.m.';
  case C of
    'd': Result := TplTwo(Day);
    'j': Result := IntToStr(Day);
    'D': Result := TplDays[DayOfWeek(D)].Substring(0, 3);
    'l': Result := TplDays[DayOfWeek(D)];
    'S':
      if (Day mod 10 = 1) and (Day <> 11) then
        Result := 'st'
      else if (Day mod 10 = 2) and (Day <> 12) then
        Result := 'nd'
      else if (Day mod 10 = 3) and (Day <> 13) then
        Result := 'rd'
      else
        Result := 'th';
    'w': Result := IntToStr(DayOfWeek(D) - 1);
    'z': Result := IntToStr(Trunc(D) - Trunc(EncodeDate(Y, 1, 1)) + 1);
    'W', 'o':
    begin
      var WeekYear := 0;
      var Week := TplIsoWeek(D, WeekYear);
      if C = 'W' then
        Result := IntToStr(Week)
      else
        Result := IntToStr(WeekYear);
    end;
    'm': Result := TplTwo(M);
    'n': Result := IntToStr(M);
    'M': Result := TplMonths[M].Substring(0, 3);
    'b': Result := TplMonths[M].Substring(0, 3).ToLower;
    'E', 'F': Result := TplMonths[M];
    'N': Result := TplPressMonths[M];
    't':
      if M = 12 then
        Result := '31'
      else
        Result := IntToStr(Trunc(EncodeDate(Y, M + 1, 1)) - Trunc(EncodeDate(Y, M, 1)));
    'y': Result := TplTwo(Y mod 100);
    'Y':
    begin
      Result := IntToStr(Y);
      Result := StringOfChar('0', 4 - Length(Result)) + Result;
    end;
    'L':
      if IsLeapYear(Y) then
        Result := 'True'
      else
        Result := 'False';
    'g': Result := IntToStr(Hour12);
    'G': Result := IntToStr(H);
    'h': Result := TplTwo(Hour12);
    'H': Result := TplTwo(H);
    'i': Result := TplTwo(N);
    's': Result := TplTwo(S);
    'u':
    begin
      Result := IntToStr(Ms * 1000);
      Result := StringOfChar('0', 6 - Length(Result)) + Result;
    end;
    'a': Result := Suffix;
    'A': Result := Suffix.Replace('.', '').ToUpper;
    'f', 'P':
      if (C = 'P') and (N = 0) and (H = 0) then
        Result := 'midnight'
      else if (C = 'P') and (N = 0) and (H = 12) then
        Result := 'noon'
      else
      begin
        Result := IntToStr(Hour12);
        if N <> 0 then
          Result := Result + ':' + TplTwo(N);
        if C = 'P' then
          Result := Result + ' ' + Suffix;
      end;
    'c': Result := DateTimeToStr(D);
    // A TDateTime has no time zone
    'e', 'I', 'O', 'r', 'T', 'U', 'Z': Result := '';
  else
    Result := C;
  end;
end;

function TplFormatDate(const Format: string; const D: TDateTime): string;
begin
  Result := '';
  var I := 1;
  while I <= Length(Format) do
  begin
    if (Format[I] = '\') and (I < Length(Format)) then
    begin
      Inc(I);
      Result := Result + Format[I];
    end
    else
      Result := Result + TplDateLetter(Format[I], D);
    Inc(I);
  end;
end;

function TplDate(const V: TValue; HasArg: Boolean; const Arg: TValue; const Usual: string): TValue;
begin
  if not TplIsDateTime(V) then
    Exit('');
  var Format := '';
  if HasArg then
    Format := TplToText(Arg);
  if Format = '' then
    Format := Usual;
  Result := TplFormatDate(Format, V.AsExtended);
end;

// ----- Strings -----

function TplTitle(const S: string): string;
begin
  Result := S;
  for var I := 1 to Length(S) do
  begin
    var Starts := True;
    if I > 1 then
    begin
      var P := Result[I - 1];
      if P.IsLetterOrDigit then
        Starts := False
      else if (P = '''') and (I > 2) and Result[I - 2].IsLower then
        // it's, but O'Neil
        Starts := False;
    end;
    if Starts then
      Result[I] := S[I].ToUpper
    else
      Result[I] := S[I].ToLower;
  end;
end;

// Adds S to Items, which has Count of them and room for more: the array is made larger by
// doubling, so that adding many takes a time in proportion to them.
procedure TplAppend(var Items: TArray<string>; var Count: Integer; const S: string);
begin
  if Count = Length(Items) then
    SetLength(Items, Count * 2 + 8);
  Items[Count] := S;
  Inc(Count);
end;

function TplWords(const S: string): TArray<string>;
begin
  Result := [];
  var Count := 0;
  var I := 1;
  while I <= Length(S) do
  begin
    var From := I;
    while (I <= Length(S)) and not S[I].IsWhiteSpace do
      Inc(I);
    if I > From then
      TplAppend(Result, Count, Copy(S, From, I - From));
    Inc(I);
  end;
  SetLength(Result, Count);
end;

function TplJoinStrings(const Parts: TArray<string>; const Between: string): string;
begin
  Result := string.Join(Between, Parts);
end;

function TplTruncateChars(const S: string; Limit: Int64): string;
begin
  if Limit <= 0 then
    Exit('');
  if (Length(S) <= Limit) or (TplCharCount(S) <= Limit) then
    Exit(S);
  Result := '';
  // Limit is less than the length here, so the characters exist
  var I := 1;
  for var N := 1 to Integer(Limit) - 1 do
  begin
    if S[I].IsHighSurrogate and (I < Length(S)) and S[I + 1].IsLowSurrogate then
      Inc(I);
    Inc(I);
  end;
  Result := Copy(S, 1, I - 1) + '…';
end;

function TplTruncateWords(const S: string; Limit: Int64): string;
begin
  if Limit <= 0 then
    Exit('');
  var Words := TplWords(S);
  if Length(Words) <= Limit then
    Exit(TplJoinStrings(Words, ' '));
  SetLength(Words, Integer(Limit));
  Result := TplJoinStrings(Words, ' ') + ' …';
end;

function TplLines(const S: string): string;
begin
  Result := S.Replace(#13#10, #10).Replace(#13, #10);
end;

function TplLineBreaks(const S: string; Escaping: Boolean): string;
begin
  var Paragraphs: TArray<string> := [];
  var Count := 0;
  var Text := TplLines(S);
  var I := 1;
  var From := 1;
  while I <= Length(Text) do
  begin
    if (Text[I] = #10) and (I < Length(Text)) and (Text[I + 1] = #10) then
    begin
      TplAppend(Paragraphs, Count, Copy(Text, From, I - From));
      while (I <= Length(Text)) and (Text[I] = #10) do
        Inc(I);
      From := I;
    end
    else
      Inc(I);
  end;
  TplAppend(Paragraphs, Count, Text.Substring(From - 1));
  SetLength(Paragraphs, Count);
  for var P := 0 to High(Paragraphs) do
  begin
    if Escaping then
      Paragraphs[P] := TplEscape(Paragraphs[P]);
    Paragraphs[P] := '<p>' + Paragraphs[P].Replace(#10, '<br>') + '</p>';
  end;
  Result := TplJoinStrings(Paragraphs, #10#10);
end;

const
  // How many times the tags are taken out; what is left can only be made to look like tags again
  // on purpose.
  TplStripPasses = 50;

// S without the parts that look like tags and comments.
function TplStripOnce(const S: string): string;
begin
  Result := '';
  var From := 0;
  // Whether a `-->` can still come: looked for once when there is none
  var HasEnd := True;
  var At := S.IndexOf('<');
  while (At >= 0) and (At + 1 < Length(S)) do
  begin
    var Next := S[At + 2];
    var Stop := -1;
    var Size := 1;
    if HasEnd and (Copy(S, At + 1, 4) = '<!--') then
    begin
      Stop := S.IndexOf('-->', At + 4);
      HasEnd := Stop >= 0;
      Size := 3;
    end;
    if (Stop < 0) and (Next.IsLetter or (Next = '/') or (Next = '!') or (Next = '?')) then
    begin
      Stop := S.IndexOf('>', At + 1);
      Size := 1;
      if Stop < 0 then
        Break;
    end;
    if Stop < 0 then
      At := S.IndexOf('<', At + 1)
    else
    begin
      Result := Result + S.Substring(From, At - From);
      From := Stop + Size;
      At := S.IndexOf('<', From);
    end;
  end;
  Result := Result + S.Substring(From);
end;

function TplStripTags(const S: string): string;
begin
  Result := S;
  for var Pass := 1 to TplStripPasses do
  begin
    var Before := Result;
    Result := TplStripOnce(Before);
    if Length(Result) = Length(Before) then
      Exit;
  end;
  Result := Result.Replace('<', '');
end;

const
  TplHexDigits = '0123456789ABCDEF';

function TplEscapeJs(const S: string): string;
begin
  Result := '';
  for var C in S do
    if (C < ' ') or (C = #$2028) or (C = #$2029) or
        (Pos(C, '\''"<>&=-;`') > 0) then
      Result := Result + '\u' + IntToHex(Ord(C), 4)
    else
      Result := Result + C;
end;

function TplUrlEncode(const S, Kept: string): string;
begin
  Result := '';
  for var B in TEncoding.UTF8.GetBytes(S) do
  begin
    var C := Char(B);
    if (B < 128) and (C.IsLetterOrDigit or (Pos(C, '_.-~') > 0) or (Pos(C, Kept) > 0)) then
      Result := Result + C
    else
      Result := Result + '%' + TplHexDigits[B div 16 + 1] + TplHexDigits[B mod 16 + 1];
  end;
end;

// ----- Lists -----

// The items a slice `from:to:step` takes out of Count items; False when Spec is not one.
function TplSlice(const Spec: string; Count: Integer; out Indexes: TArray<Integer>): Boolean;
begin
  Indexes := [];
  var Parts := Spec.Split([':']);
  if (Spec = '') or (Length(Parts) > 3) then
    Exit(False);
  var Step: Int64 := 1;
  if (Length(Parts) = 3) and (Trim(Parts[2]) <> '') and
      (not TplReadInt64(Trim(Parts[2]), Step) or (Step = 0)) then
    Exit(False);
  // Past the ends a bound and a step count as if they were at them
  if Step > Count + 1 then
    Step := Count + 1
  else if Step < -Count - 1 then
    Step := -Count - 1;
  var Bounds: array[0..1] of Int64;
  if Step > 0 then
    Bounds := [0, Count]
  else
    Bounds := [Count - 1, -1];
  for var I := 0 to 1 do
  begin
    var Text := '';
    // A single number is where the slice stops
    if Length(Parts) > 1 then
      Text := Trim(Parts[I])
    else if I = 1 then
      Text := Trim(Parts[0]);
    if Text = '' then
      Continue;
    var N: Int64 := 0;
    if not TplReadInt64(Text, N) then
      Exit(False);
    if N < -Count then
      N := -Count - 1;
    if N < 0 then
      N := N + Count;
    var Last: Int64 := Count;
    if Step < 0 then
      Last := Count - 1
    else if N < 0 then
      N := 0;
    if N > Last then
      N := Last;
    Bounds[I] := N;
  end;
  var At := Bounds[0];
  var Taken := 0;
  while ((Step > 0) and (At < Bounds[1])) or ((Step < 0) and (At > Bounds[1])) do
  begin
    if Taken = Length(Indexes) then
      SetLength(Indexes, Taken * 2 + 8);
    Indexes[Taken] := Integer(At);
    Inc(Taken);
    At := At + Step;
  end;
  SetLength(Indexes, Taken);
  Result := True;
end;

function TplSliceOf(const V, Arg: TValue): TValue;
begin
  var Items: TArray<TValue> := [];
  var Indexes: TArray<Integer> := [];
  if not TplItems(V, Items) or not TplSlice(TplToText(Arg), Length(Items), Indexes) then
    Exit(V);
  if TplIsText(V) then
  begin
    var Text := '';
    for var I in Indexes do
      Text := Text + TplToText(Items[I]);
    Exit(TplString(Text, TplIsSafe(V)));
  end;
  var Taken: TArray<TValue> := [];
  SetLength(Taken, Length(Indexes));
  for var I := 0 to High(Indexes) do
    Taken[I] := Items[Indexes[I]];
  Result := TplList(Taken);
end;

type
  TTplSortItem = record
    Key: TValue;
    Item: TValue;
  end;

// The items of V sorted by their part Arg (a path, or an index); an empty string when V is not a
// list or two of the parts have no order.
function TplDictSort(const V, Arg: TValue; Reversed: Boolean): TValue;
begin
  var Items: TArray<TValue> := [];
  if TplIsText(V) or not TplItems(V, Items) then
    Exit('');
  var Path := TplToText(Arg).Split(['.']);
  var Sorted: TArray<TTplSortItem> := [];
  SetLength(Sorted, Length(Items));
  for var I := 0 to High(Items) do
  begin
    Sorted[I].Item := Items[I];
    var Missing := 0;
    Sorted[I].Key := TplFollow(Items[I], Path, 0, Missing);
    if Missing >= 0 then
      Sorted[I].Key := TValue.Empty;
    if TplCompare(Sorted[I].Key, Sorted[0].Key) = TplNoOrder then
      Exit('');
  end;
  TArray.Sort<TTplSortItem>(
    Sorted,
    TComparer<TTplSortItem>.Construct(
      function(const L, R: TTplSortItem): Integer
      begin
        Result := TplCompare(L.Key, R.Key);
        if Reversed then
          Result := -Result;
      end
    )
  );
  for var I := 0 to High(Items) do
    Items[I] := Sorted[I].Item;
  Result := TplList(Items);
end;

function TplJoin(const V, Arg: TValue; Escaping: Boolean): TValue;
begin
  var Items: TArray<TValue> := [];
  if not TplItems(V, Items) then
    Exit(V);
  if V.Kind = TTypeKind.tkUnknown then
    Exit('');
  var Parts: TArray<string> := [];
  SetLength(Parts, Length(Items));
  for var I := 0 to High(Items) do
    Parts[I] := TplWritten(Items[I], Escaping);
  Result := TplString(TplJoinStrings(Parts, TplWritten(Arg, Escaping)), Escaping);
end;

const
  // The integers added as Int64, and those added to a Currency as one: beyond them the sum is a
  // Double.
  TplIntegerLimit = Int64(1) shl 61;
  TplCurrencyLimit = 100000000000000;

function TplIsBelow(N, Limit: Int64): Boolean;
begin
  Result := (N < Limit) and (N > -Limit);
end;

// Whether V can be added as a Currency.
function TplFitsCurrency(const V: TValue): Boolean;
begin
  var N: Int64 := 0;
  if TplTryInt(V, N) then
    Result := TplIsBelow(N, TplCurrencyLimit)
  else
    Result := V.IsType<Currency> and TplIsBelow(Trunc(V.AsExtended), TplCurrencyLimit);
end;

function TplAdd(const V, Arg: TValue): TValue;
begin
  var A: Int64 := 0;
  var B: Int64 := 0;
  if TplIntOf(V, A) and TplIntOf(Arg, B) then
  begin
    if TplIsBelow(A, TplIntegerLimit) and TplIsBelow(B, TplIntegerLimit) then
      Exit(A + B);
    Exit(Double(A) + Double(B));
  end;
  // A string that spells an integer counts as one beside a number
  if TplIsNumber(V) and TplIsText(Arg) and TplIntOf(Arg, B) then
    Exit(TplAdd(V, B));
  if TplIsText(V) and TplIsNumber(Arg) and TplIntOf(V, A) then
    Exit(TplAdd(A, Arg));
  if TplIsNumber(V) and TplIsNumber(Arg) then
  begin
    if TplFitsCurrency(V) and TplFitsCurrency(Arg) then
      Exit(V.AsCurrency + Arg.AsCurrency);
    Exit(TplToDouble(V) + TplToDouble(Arg));
  end;
  if TplIsText(V) and TplIsText(Arg) then
    Exit(TplString(TplToText(V) + TplToText(Arg), TplIsSafe(V) and TplIsSafe(Arg)));
  var Items: TArray<TValue> := [];
  var More: TArray<TValue> := [];
  if V.IsArray or (V.Kind = TTypeKind.tkClass) then
    if (Arg.IsArray or (Arg.Kind = TTypeKind.tkClass)) and TplItems(V, Items) and
        TplItems(Arg, More) then
      Exit(TplList(Items + More));
  Result := '';
end;

function TplPluralize(const V: TValue; HasArg: Boolean; const Arg: TValue): TValue;
begin
  var Forms := '';
  if HasArg then
    Forms := TplToText(Arg)
  else
    Forms := 's';
  if Pos(',', Forms) = 0 then
    Forms := ',' + Forms;
  var Parts := Forms.Split([',']);
  if Length(Parts) > 2 then
    Exit('');
  var One := True;
  var N: Int64 := 0;
  var Count := 0;
  if TplIntOf(V, N) then
    One := N = 1
  else if TplIsNumber(V) then
    One := TplToDouble(V) = 1
  else if TplIsText(V) or not TplLength(V, Count) then
    Exit('')
  else
    One := Count = 1;
  if One then
    Result := Parts[0]
  else
    Result := Parts[1];
end;

function TplYesNo(const V: TValue; HasArg: Boolean; const Arg: TValue): TValue;
begin
  var Forms := 'yes,no,maybe';
  if HasArg then
    Forms := TplToText(Arg);
  var Parts := Forms.Split([',']);
  if Length(Parts) < 2 then
    Exit(V);
  if V.Kind = TTypeKind.tkUnknown then
  begin
    if Length(Parts) > 2 then
      Exit(Parts[2]);
    Exit(Parts[1]);
  end;
  if TplTrue(V) then
    Result := Parts[0]
  else
    Result := Parts[1];
end;

function TplFirstOrLast(const V: TValue; First: Boolean): TValue;
begin
  var Items: TArray<TValue> := [];
  if not TplItems(V, Items) or (Length(Items) = 0) then
    Exit('');
  if First then
    Result := Items[0]
  else
    Result := Items[High(Items)];
end;

function TplJsonScript(const V: TValue; HasArg: Boolean; const Arg: TValue): TValue;
begin
  var Id := '';
  if HasArg then
    Id := ' id="' + TplEscape(TplToText(Arg)) + '"';
  var Json := TplToJson(V, 0);
  Json := Json.Replace('<', '\u003C').Replace('>', '\u003E').Replace('&', '\u0026');
  Result := TplSafe('<script' + Id + ' type="application/json">' + Json + '</script>');
end;

function TplDivisibleBy(const V, Arg: TValue): TValue;
begin
  var A: Int64 := 0;
  var B: Int64 := 0;
  if not TplIntOf(V, A) or not TplIntOf(Arg, B) then
    raise TTplProblem.Create('`divisibleby` needs two integers');
  if B = 0 then
    raise TTplProblem.Create('`divisibleby` cannot divide by 0');
  // Every integer is divisible by -1, and Low(Int64) mod -1 does not fit
  Result := (B = -1) or (A mod B = 0);
end;

// A limit of truncatechars or truncatewords; the text is left as it is when Arg is not an
// integer.
function TplTruncate(const V, Arg: TValue; Words: Boolean): TValue;
begin
  var Limit: Int64 := 0;
  if not TplIntOf(Arg, Limit) then
    Exit(V);
  if Words then
    Result := TplString(TplTruncateWords(TplToText(V), Limit), TplIsSafe(V))
  else
    Result := TplString(TplTruncateChars(TplToText(V), Limit), TplIsSafe(V));
end;

// Applies a built-in filter. Escaping is whether the place escapes HTML.
function TplApply(
  Filter: TTplFilter;
  const V: TValue;
  HasArg: Boolean;
  const Arg: TValue;
  Escaping: Boolean
): TValue;
begin
  var Safe := TplIsSafe(V);
  case Filter of
    TTplFilter.tfAdd: Result := TplAdd(V, Arg);
    TTplFilter.tfCapFirst:
    begin
      var S := TplToText(V);
      if S <> '' then
        S[1] := S[1].ToUpper;
      Result := TplString(S, Safe);
    end;
    TTplFilter.tfCut:
    begin
      var S := TplToText(Arg);
      // Taking `;` out of safe text breaks its entities
      Result := TplToText(V);
      if S <> '' then
        Result := TplToText(V).Replace(S, '');
      Result := TplString(Result.AsString, Safe and (S <> ';'));
    end;
    TTplFilter.tfDate: Result := TplDate(V, HasArg, Arg, 'N j, Y');
    TTplFilter.tfDefault:
      if TplTrue(V) then
        Result := V
      else
        Result := Arg;
    TTplFilter.tfDefaultIfNone:
      if V.Kind = TTypeKind.tkUnknown then
        Result := Arg
      else
        Result := V;
    TTplFilter.tfDictSort: Result := TplDictSort(V, Arg, False);
    TTplFilter.tfDictSortReversed: Result := TplDictSort(V, Arg, True);
    TTplFilter.tfDivisibleBy: Result := TplDivisibleBy(V, Arg);
    TTplFilter.tfEscape: Result := TplSafe(TplWritten(V, True));
    TTplFilter.tfEscapeJs: Result := TplEscapeJs(TplToText(V));
    TTplFilter.tfFirst: Result := TplFirstOrLast(V, True);
    TTplFilter.tfFloatFormat: Result := TplFloatFormat(V, HasArg, Arg);
    TTplFilter.tfForceEscape: Result := TplSafe(TplEscape(TplToText(V)));
    TTplFilter.tfJoin: Result := TplJoin(V, Arg, Escaping);
    TTplFilter.tfJsonScript: Result := TplJsonScript(V, HasArg, Arg);
    TTplFilter.tfLast: Result := TplFirstOrLast(V, False);
    TTplFilter.tfLength:
    begin
      var Count := 0;
      TplLength(V, Count);
      Result := Count;
    end;
    TTplFilter.tfLineBreaks:
      Result := TplSafe(TplLineBreaks(TplToText(V), Escaping and not Safe));
    TTplFilter.tfLineBreaksBr:
      Result := TplSafe(TplLines(TplWritten(V, Escaping)).Replace(#10, '<br>'));
    TTplFilter.tfLower: Result := TplString(TplToText(V).ToLower, Safe);
    // ToHtml escapes the HTML in the text, also when the text is marked as safe
    TTplFilter.tfMarkdown: Result := TplSafe(TMarkdown.ToHtml(TplToText(V)));
    TTplFilter.tfPluralize: Result := TplPluralize(V, HasArg, Arg);
    TTplFilter.tfSafe: Result := TplSafe(TplToText(V));
    TTplFilter.tfSafeSeq:
    begin
      var Items: TArray<TValue> := [];
      if not TplItems(V, Items) then
        Exit(V);
      for var I := 0 to High(Items) do
        Items[I] := TplSafe(TplToText(Items[I]));
      Result := TplList(Items);
    end;
    TTplFilter.tfSlice: Result := TplSliceOf(V, Arg);
    TTplFilter.tfStripTags: Result := TplString(TplStripTags(TplToText(V)), Safe);
    TTplFilter.tfTime: Result := TplDate(V, HasArg, Arg, 'P');
    TTplFilter.tfTitle: Result := TplString(TplTitle(TplToText(V)), Safe);
    TTplFilter.tfTruncateChars: Result := TplTruncate(V, Arg, False);
    TTplFilter.tfTruncateWords: Result := TplTruncate(V, Arg, True);
    TTplFilter.tfUpper: Result := TplToText(V).ToUpper;
    TTplFilter.tfUrlEncode:
    begin
      var Kept: string := '/';
      if HasArg then
        Kept := TplToText(Arg);
      Result := TplUrlEncode(TplToText(V), Kept);
    end;
    TTplFilter.tfWordCount: Result := Length(TplWords(TplToText(V)));
  else
    Result := TplYesNo(V, HasArg, Arg);
  end;
end;
