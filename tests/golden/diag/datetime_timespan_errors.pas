program DateTimeTimeSpanErrors;

// TTimeSpan declares D + Span, Span + D and D - Span with TDateTime
// (docs/spec/stdlib/System/TTimeSpan.md 3.2) but not Span - D (E0735), and a TInstant does not
// take the TDateTime operators (E0735).

var
  D: TDateTime;
  S: TTimeSpan;
  I: TInstant;
begin
  WriteLn(S - D);
  WriteLn(S - 1.5);
  D := I + S + D;
end.
