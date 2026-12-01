program SerialRules;

// The string forms of TSerialRules (TDateTime, TTimeSpan) in both directions, the inputs they
// refuse, and IsDefault<T>.
uses System.SysUtils, System.DateUtils, System.TimeSpan, Puy.Serialization;

type
  TPoint = record
    X, Y: Integer;
  end;

  TColor = (Red, Green);
  TColors = set of TColor;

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

begin
  WriteLn('TDateTime:');
  DateTimes;
  WriteLn('TTimeSpan:');
  TimeSpans;
  WriteLn('IsDefault:');
  Defaults;
end.
