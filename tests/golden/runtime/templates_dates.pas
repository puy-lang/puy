// puy-test: clock=0
program TemplatesDates;

// The filters `date` and `time`, the tag `now` and dates written as they are
// (docs/spec/stdlib/Puy.Templates/README.md 4.3, 5.2).

uses
  Puy.Templates, Puy.Testing, System.SysUtils;

procedure Show(const Format: string; const D: TDateTime);
begin
  WriteLn(Format, ' => ', TTemplate.Parse('{{ d|date:"' + Format + '" }}').Render(['d',
      TValue.From<TDateTime>(D)]));
end;

begin
  var D: TDateTime := EncodeDate(2026, 3, 5) + EncodeTime(13, 4, 9, 45);
  var Formats: TArray<string> := ['d j D l S w z', 'W o t L', 'm n M b F N E', 'y Y', 'g G h H i s u f P a A', 'c',
      '[eIOrTUZ]', '\Y\\ q-B', 'Y-m-d\TH:i:s'];
  for var F in Formats do
    Show(F, D);
  // The names of the months and the suffixes of the days
  for var M := 1 to 12 do
    Write(TTemplate.Parse('{{ d|date:"N jS, " }}').Render(['d',
        TValue.From<TDateTime>(EncodeDate(2024, M, M + 10))]));
  WriteLn;
  // The weeks around New Year belong to the year of their Thursday
  Show('o W z', EncodeDate(2026, 1, 1));
  Show('o W z', EncodeDate(2027, 1, 1));
  Show('o W z', EncodeDate(2024, 12, 30));
  Show('L t z', EncodeDate(2024, 2, 29));
  var Times: TArray<Double> := [EncodeTime(0, 0, 0, 0), EncodeTime(0, 5, 0, 0), EncodeTime(12, 0, 0, 0),
      EncodeTime(12, 30, 0, 0), EncodeTime(15, 0, 0, 0)];
  for var H in Times do
    Show('P / f a / g', EncodeDate(2026, 1, 1) + H);

  var T := TTemplate.Parse('{{ d }} {{ day }} {{ hour }} {{ d|date }} {{ d|time }} ' +
      '[{{ "2026-01-01"|date:"Y" }}{{ 5|date }}{{ none|time }}] {% if day < d %}<{% endif %}');
  var C := TTemplateContext.Create;
  C.Add<TDateTime>('d', D);
  C.Add<TDate>('day', D.DatePart);
  C.Add<TTime>('hour', D.TimePart);
  WriteLn(T.Render(C));

  TTestClock.Freeze;
  TTestClock.SetNow(TInstant.Parse('2026-12-23T00:00:00Z'));
  WriteLn(TTemplate.Parse('{% now "Y" %} {% now "Y" as y %}{{ y }}').Render);
  // Only a format written in the template is safe
  WriteLn(TTemplate.Parse('{% now "<\b>" %} {% now f %} {% now f as y %}{{ y }}').Render(['f', '<\b>']));
end.
