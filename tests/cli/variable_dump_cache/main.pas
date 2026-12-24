program Main;

// The runs with and without the values of the variables keep their compiled modules apart
// (docs/spec/packages.md 13): the children run the same file with and without
// `PUY_VARIABLE_DUMP`, and each finds in the cache what the ones before it compiled.

uses
  Puy.Process,
  System.SysUtils;

procedure Fail(Code: Integer);
begin
  WriteLn(1 div (Code - Code));
end;

procedure RunChild(const Dump: string);
begin
  var Child := TCommand.CreateSelf.Arg('child').Env('PUY_VARIABLE_DUMP', Dump);
  WriteLn(Dump, ': ', Child.Output(False).StderrText.Contains('Code = 3'));
end;

begin
  if ParamStr(1) = 'child' then
    Fail(3);
  RunChild('0');
  RunChild('1');
  RunChild('1');
  RunChild('0');
end.
