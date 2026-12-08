program SerialRules;

// The string forms of TSerialRules (TDateTime, TTimeSpan, TGUID) in both directions, the inputs
// they refuse, IsDefault<T>, the type OrdinalRoot follows an ordinal type to, and the decimal
// texts TryDecimalToCurrency reads with and without leading zeros.
uses System.SysUtils, System.DateUtils, System.TimeSpan, System.Rtti, Puy.Serialization;

type
  TPoint = record
    X, Y: Integer;
  end;

  TColor = (Red, Green);
  TColors = set of TColor;
  TShade = (Light, Mid, Dark, Black);
  TGrey = TShade.Mid..TShade.Dark;
  TCount = type Integer;
  TSmallCount = 0..9;
  TPositive = type TCount;

  TItem = class
  end;

procedure DateTimes;
begin
  var Values: TArray<TDateTime> := [EncodeDateTime(2026, 11, 1, 12, 4, 5, 123),
    EncodeDate(2026, 11, 1), EncodeDate(1, 1, 1), EncodeDateTime(9999, 12, 31, 23, 59, 59, 999),
    EncodeDateTime(1899, 12, 29, 6, 0, 0, 0), EncodeDate(2026, 11, 1) + 0.49999999 / 86400000];
  for var V in Values do
    WriteLn('  ', TSerialRules.DateTimeToString(V));
  var Ranges: TArray<TDateTime> := [-700000, 3000000, StrToFloat('NaN')];
  for var V in Ranges do
    try
      TSerialRules.DateTimeToString(V);
    except
      on E: ESerializationError do
        WriteLn('  ', E.Message, ' [', Ord(E.Errors[0].Kind) = Ord(TSerialErrorKind.sekOutOfRange),
          ']');
    end;
  var Texts: TArray<string> := ['2026-11-01', '2026-11-01T12:04', '2026-11-01T12:04:05',
    '2026-11-01T12:04:05.1', '2026-11-01T12:04:05.123456789', '0001-01-01T00:00:00',
    '9999-12-31T23:59:59.999', '1899-12-29T06:00', '2024-02-29', '2025-02-29', '0000-01-01',
    '2026-13-01', '2026-11-01t12:04', '2026-11-01 12:04', '2026-11-01T12:04Z',
    '2026-11-01T12:04:05+09:00', '2026-11-01T24:00', '2026-11-01T12:60', '2026-11-01T12:04:60',
    '2026-11-01T12:04:05.', '2026-11-01T12:04:05.1234567890', '2026-1-01', '+2026-11-01',
    '2026-11-01T12', '2026-11-01T12:04:5', ''];
  for var S in Texts do
  begin
    var V: TDateTime;
    if TSerialRules.TryStringToDateTime(S, V) then
      WriteLn('  ', S, ' -> ', FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', V), ' (',
        TSerialRules.DateTimeToString(V), ')')
    else
      WriteLn('  ', S, ' -> invalid');
  end;
end;

procedure TimeSpans;
begin
  var Values: TArray<TTimeSpan> := [TTimeSpan.Zero, TTimeSpan.Create(1, 2, 30, 0),
    TTimeSpan.FromSeconds(1.5), TTimeSpan.FromTicks(-1), TTimeSpan.FromTicks(1),
    TTimeSpan.Create(3, 0, 0, 0), TTimeSpan.Create(0, 0, 5), TTimeSpan.Create(0, 7, 0),
    TTimeSpan.FromTicks(TTimeSpan.TicksPerDay + 1), TTimeSpan.MinValue, TTimeSpan.MaxValue,
    TTimeSpan.FromTicks(-TTimeSpan.TicksPerHour * 25)];
  for var V in Values do
  begin
    var S := TSerialRules.TimeSpanToString(V);
    var Back: TTimeSpan;
    var Ok := TSerialRules.TryStringToTimeSpan(S, Back);
    WriteLn('  ', V.Ticks, ' -> ', S, ' -> ', Ok, ' ', Back.Ticks);
  end;
  var Texts: TArray<string> := ['PT0S', 'P0D', 'P1D', 'PT1H', 'PT1M', 'PT1S', 'PT0.5S',
    'PT0.0000001S', 'P1DT2H30M', 'PT36H', 'PT90M', 'PT0001.10S', '-PT1S', 'P10675199DT2H48M5.4775807S',
    '-P10675199DT2H48M5.4775808S', 'P10675199DT2H48M5.4775808S', 'P99999999999999999999D', '',
    'P', 'PT', '-P', 'P1DT', 'P1Y', 'P1M', 'P1W', 'PT1D', 'P1H', 'PT1S2M', 'PT1H1H',
    'PT0.00000001S', 'PT1.5M', 'PT.5S', 'PT1.S', 'P1D2D', 'pt1s', 'PT1s', ' PT1S', 'PT1S ',
    '+PT1S', 'PT-1S', 'P1DT1H1M1.25S'];
  for var S in Texts do
  begin
    var V: TTimeSpan;
    if TSerialRules.TryStringToTimeSpan(S, V) then
      WriteLn('  ''', S, ''' -> ', V.Ticks)
    else
      WriteLn('  ''', S, ''' -> invalid');
  end;
end;

procedure Guids;
begin
  var Values: TArray<TGUID> := [TGUID.Empty,
    TGUID.Create('{0F8FAD5B-D9CB-469F-A165-70867728950E}'),
    TGUID.Create('{FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF}')];
  for var V in Values do
  begin
    var S := TSerialRules.GuidToString(V);
    var Back: TGUID;
    var Ok := TSerialRules.TryStringToGuid(S, Back);
    WriteLn('  ', V.ToString, ' -> ', S, ' -> ', Ok, ' ', Back = V);
  end;
  var Texts: TArray<string> := ['0f8fad5b-d9cb-469f-a165-70867728950e',
    '0F8FAD5B-D9CB-469F-A165-70867728950E', '{0f8fad5b-d9cb-469f-a165-70867728950e}',
    '{0F8FAD5B-d9cb-469f-A165-70867728950E}', '0f8fad5bd9cb469fa16570867728950e',
    '{0f8fad5b-d9cb-469f-a165-70867728950e', '0f8fad5b-d9cb-469f-a165-70867728950e}',
    'urn:uuid:0f8fad5b-d9cb-469f-a165-70867728950e', '0f8fad5b-d9cb-469f-a165-70867728950',
    '0f8fad5b-d9cb-469f-a165-70867728950g', ' 0f8fad5b-d9cb-469f-a165-70867728950e', '{}', ''];
  for var S in Texts do
  begin
    var V: TGUID;
    if TSerialRules.TryStringToGuid(S, V) then
      WriteLn('  ''', S, ''' -> ', V.ToString)
    else
      WriteLn('  ''', S, ''' -> invalid');
  end;
end;

procedure Defaults;
begin
  var P := Default(TPoint);
  var Q := P;
  Q.Y := 1;
  var Empty: TArray<Integer> := [];
  var Item := TItem.Create;
  try
    WriteLn('  ', TSerialRules.IsDefault<Integer>(0), ' ', TSerialRules.IsDefault<Integer>(1),
      ' ', TSerialRules.IsDefault<Double>(StrToFloat('-0')), ' ',
      TSerialRules.IsDefault<Double>(StrToFloat('NaN')), ' ', TSerialRules.IsDefault<string>(''),
      ' ', TSerialRules.IsDefault<string>('a'), ' ', TSerialRules.IsDefault<Boolean>(False));
    WriteLn('  ', TSerialRules.IsDefault<TColor>(TColor.Red), ' ',
      TSerialRules.IsDefault<TColor>(TColor.Green), ' ', TSerialRules.IsDefault<TColors>([]), ' ',
      TSerialRules.IsDefault<TColors>([TColor.Red]), ' ', TSerialRules.IsDefault<TPoint>(P), ' ',
      TSerialRules.IsDefault<TPoint>(Q));
    WriteLn('  ', TSerialRules.IsDefault<TArray<Integer>>(Empty), ' ',
      TSerialRules.IsDefault<TArray<Integer>>([0]), ' ', TSerialRules.IsDefault<TItem>(nil), ' ',
      TSerialRules.IsDefault<TItem>(Item), ' ', TSerialRules.IsDefault<TDateTime>(0), ' ', TSerialRules.IsDefault<Currency>(0));
  finally
    Item.Free;
  end;
end;

procedure Roots;
begin
  var Ctx := Default(TRttiContext);
  var Infos: TArray<PTypeInfo> := [TypeInfo(TGrey), TypeInfo(TShade), TypeInfo(TCount),
    TypeInfo(TPositive), TypeInfo(TSmallCount), TypeInfo(Integer), TypeInfo(TPoint), TypeInfo(TColors)];
  for var P in Infos do
    WriteLn('  ', Ctx.GetType(P).Name, ' -> ', Ctx.GetType(TSerialRules.OrdinalRoot(P)).Name);
end;

// TryDecimalToCurrency on each text, without and with leading zeros: the value or 'no'.
procedure Decimals;
var
  V: Currency;
begin
  var Texts: TArray<string> := ['0', '-0', '12.5', '0.0001', '-0.0001', '1.2345', '1.23456',
    '007.5', '-00', '0.5', '922337203685477.5807', '922337203685477.5808',
    '-922337203685477.5808', '-922337203685477.5809', '0922337203685477.5807',
    '9223372036854775807', '1e2', '+1', ' 1', '1 ', '1.', '.5', '-', '', '1,5'];
  for var S in Texts do
  begin
    Write('  ''', S, '''');
    for var Zeros := False to True do
      if TSerialRules.TryDecimalToCurrency(S, Zeros, V) then
        Write(' ', TValue.From<Currency>(V).ToString)
      else
        Write(' no');
    WriteLn;
  end;
end;

begin
  WriteLn('TDateTime:');
  DateTimes;
  WriteLn('TTimeSpan:');
  TimeSpans;
  WriteLn('TGUID:');
  Guids;
  WriteLn('IsDefault:');
  Defaults;
  WriteLn('OrdinalRoot:');
  Roots;
  WriteLn('TryDecimalToCurrency:');
  Decimals;
end.
