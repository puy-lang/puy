program DateTimeTimeSpan;

// TDateTime with TTimeSpan (docs/spec/stdlib/System/TTimeSpan.md 3.2): D + Span, Span + D and
// D - Span move D as AddMilliseconds does, the span rounded to the nearest millisecond (half to
// even); D2.Subtract(D1) and TTimeSpan.Between(D1, D2) give the difference of the two values
// rounded to the millisecond. Before 1899-12-30, across midnight, and at the years 1 and 9999.

uses
  System.SysUtils;

procedure Show(const D: TDateTime);
begin
  WriteLn(D.ToString, ' (', FloatToStr(D), ')');
end;

procedure Fails(const What: string; const D: TDateTime; const S: TTimeSpan; Back: Boolean);
begin
  try
    if Back then
      Show(D - S)
    else
      Show(D + S);
  except
    on E: ERangeError do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

var
  D, E: TDateTime;
  S: TTimeSpan;
begin
  // Across 23:59:59.999, both ways and from either side
  D := TDateTime.Create(2026, 12, 31, 23, 59, 59, 999);
  S := TTimeSpan.FromMilliseconds(1);
  Show(D + S);
  Show(S + D);
  Show(D + S - S);
  Show(TDateTime.Create(2027, 1, 1) - S);
  Show(D + TTimeSpan.Create(1, 2, 3, 4, 5));
  Show(D - TTimeSpan.FromDays(-1));

  // Below a millisecond: half to even, as Round (0.5 ms to 0, 1.5 ms and 2.5 ms to 2)
  Show(D + TTimeSpan.Create(4999));
  Show(D + TTimeSpan.Create(5000));
  Show(D + TTimeSpan.Create(5001));
  Show(D + TTimeSpan.Create(15000));
  Show(D + TTimeSpan.Create(25000));
  Show(D - TTimeSpan.Create(5000));
  Show(D - TTimeSpan.Create(15000));
  Show(D + TTimeSpan.Create(-5000));
  Show(D + TTimeSpan.Create(-15000));

  // Before 1899-12-30 the fraction counts away from zero (-1.25 is 1899-12-29 06:00)
  E := -1.25;
  Show(E + TTimeSpan.FromHours(1));
  Show(E - TTimeSpan.FromHours(1));
  Show(E + TTimeSpan.FromHours(42));
  Show(TDateTime(-0.5) + TTimeSpan.FromHours(12));
  WriteLn(TTimeSpan.Between(E, 0.25).ToString);

  // The difference: Subtract and Between agree, either way round; D2 - D1 stays the days
  D := TDateTime.Create(2026, 3, 7, 14, 5, 9, 45);
  E := TDateTime.Create(2024, 2, 29, 23, 0);
  WriteLn(D.Subtract(E).ToString, ' ', TTimeSpan.Between(E, D).ToString);
  WriteLn(E.Subtract(D).ToString, ' ', TTimeSpan.Between(D, E).ToString);
  WriteLn(D.Subtract(E) = TTimeSpan.Between(E, D), ' ', D.Subtract(D).ToString);
  WriteLn(FloatToStr(TDateTime.Create(2026, 1, 2) - TDateTime.Create(2026, 1, 1)));
  // Each value is rounded to the millisecond first: 0.4 ms and 0.6 ms apart from 0
  WriteLn(TTimeSpan.Between(0, 0.4 / MSecsPerDay).Ticks, ' ',
    TTimeSpan.Between(0, 0.6 / MSecsPerDay).Ticks, ' ',
    TTimeSpan.Between(0.6 / MSecsPerDay, 0).Ticks);
  WriteLn(E + D.Subtract(E) = D);
  // The whole range
  WriteLn(TTimeSpan.Between(TDateTime.Create(1, 1, 1),
    TDateTime.Create(9999, 12, 31, 23, 59, 59, 999)).ToString);

  // The years 1 and 9999: up to the edge, and past it
  Show(TDateTime.Create(9999, 12, 31) + TTimeSpan.Create(0, 23, 59, 59, 999));
  Fails('past 9999', TDateTime.Create(9999, 12, 31), TTimeSpan.FromDays(1), False);
  Fails('past 9999 by 0.5 ms', TDateTime.Create(9999, 12, 31, 23, 59, 59, 999),
    TTimeSpan.Create(5001), False);
  Show(TDateTime.Create(1, 1, 1) + S);
  Show(TDateTime.Create(1, 1, 1) + S - S);
  Fails('before 1', TDateTime.Create(1, 1, 1), S, True);
  Fails('before 1 by adding', TDateTime.Create(1, 1, 1), -S, False);
  Fails('MaxValue', D, TTimeSpan.MaxValue, False);
  Fails('MinValue', D, TTimeSpan.MinValue, True);
  Fails('MinValue added', D, TTimeSpan.MinValue, False);
  // A value out of the range to begin with
  Fails('out of range', 3000000, S, False);
  try
    WriteLn(TTimeSpan.Between(0, -700000).ToString);
  except
    on Ex: ERangeError do
      WriteLn('Between: ', Ex.ClassName, ': ', Ex.Message);
  end;
  try
    WriteLn(TDateTime(-700000).Subtract(0).ToString);
  except
    on Ex: ERangeError do
      WriteLn('Subtract: ', Ex.ClassName, ': ', Ex.Message);
  end;
end.
