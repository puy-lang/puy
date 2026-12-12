// A name the file declares keeps the spelling it is written with, wherever it is written; the
// other names of `System` are still written as declared.
program DeclaredWins;

type
  TColor = (red, green, input);
  TBox<high> = record
    pred: high;
    property succ: high read pred;
  end;

function length(const S: string): integer;
begin
  Result := 0;
end;

procedure Show(abs: integer);
begin
  writeln(abs, length('x'), LENGTH('y'));
end;

begin
  for var inc := 1 to 2 do
    Show(inc);
  writeln(input, ord(green));
  const sqr = 2;
  writeln(sqr, sqrt(sqr), succ(1), pred(1), high(1), low(1));
  try
    halt(1);
  except
    on odd: exception do
      writeln(odd.Message);
  end;
end.
