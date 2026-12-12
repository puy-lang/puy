program ExprCalc;

// A calculator whose parser is an extension written in Rust: the unit
// Calc.Expr comes from the crate in native/calc (see `puy.toml`). It shows the
// parts of an extension: a function, a class, an exception and a callback
// into Pascal.
//
// Running it takes Cargo: the first `puy run main.pas` builds a custom puy
// with the extension, which takes minutes, and later runs reuse it. With a
// puy built from this repository, set PUY_SOURCE_DIR to the repository, so
// that the crate builds against its sources.

uses
  Calc.Expr,
  System.Generics.Collections,
  System.SysUtils;

procedure Show(const Source: string);
begin
  WriteLn(Source, ' = ', Format('%.2f', [Evaluate(Source)]));
end;

procedure ShowError(const Source: string);
begin
  try
    Show(Source);
  except
    on E: ECalcError do
      WriteLn(Source, ' -> ', E.ClassName, ': ', E.Message);
  end;
end;

var
  Prices: TDictionary<string, Double>;
  Lookup: TVariableLookup;
  Expr: TExpression;
  Variable: string;

begin
  // A function of the extension
  Show('1 + 2 * 3');
  Show('(1 + 2) * 3');
  Show('-2.5 * (4 - 10) / 3');

  // Its errors are exceptions of a class the extension declares
  ShowError('2 * (3 + )');
  ShowError('1 / (2 - 2)');
  ShowError('price * 2');

  // A class of the extension (reference counted: no Free), whose Evaluate
  // calls back into Pascal for the value of each variable
  Prices := TDictionary<string, Double>.Create;
  try
    Expr := TExpression.Create('(price - discount) * qty');
    WriteLn('expression: ', Expr.Source);
    Write('variables:');
    for Variable in Expr.Variables do
      Write(' ', Variable);
    WriteLn;

    Lookup :=
        function(const Name: string): Double
        begin
          if not Prices.TryGetValue(Name, Result) then
            raise EArgumentException.CreateFmt('no price for %s', [Name]);
        end;

    Prices.AddOrSetValue('price', 12.5);
    Prices.AddOrSetValue('discount', 2);
    Prices.AddOrSetValue('qty', 3);
    WriteLn('total: ', Format('%.2f', [Expr.Evaluate(Lookup)]));
    Prices.AddOrSetValue('qty', 10);
    WriteLn('total: ', Format('%.2f', [Expr.Evaluate(Lookup)]));

    // An exception raised in the callback passes through the extension as it
    // is
    Prices.Remove('discount');
    try
      Expr.Evaluate(Lookup);
    except
      on E: EArgumentException do
        WriteLn('lookup failed: ', E.ClassName, ': ', E.Message);
    end;
  finally
    Prices.Free;
  end;
end.
