// A name the file declares keeps the spelling it is written with, wherever it is written; the
// other names of `System` are still written as declared.
program DeclaredWins;

type
  TColor = (red, green, input);
  TBox<high> = record
    pred: high;
    property succ: high read pred;
  end;

function length(const S: string): Integer;
begin
  Result := 0;
end;

procedure Show(abs: Integer);
begin
  WriteLn(abs, length('x'), LENGTH('y'));
end;

begin
  for var inc := 1 to 2 do
    Show(inc);
  WriteLn(input, Ord(green));
  const sqr = 2;
  WriteLn(sqr, Sqrt(sqr), succ(1), pred(1), high(1), Low(1));
  try
    Halt(1);
  except
    on odd: Exception do
      WriteLn(odd.Message);
  end;
end.
