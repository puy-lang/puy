// puy-test: test-ext
// An extension function that lets go of the last reference to a Pascal value (a callable value
// it kept) lets the VM release it as the call returns: the destructor of an instance the value
// captured runs right after the call, before the next statement (`docs/spec/extensions.md` 5.1;
// the fast path of `CallExt` goes on through the release job).
program ExtReleaseAfterCall;

uses System.SysUtils, TestExt;

type
  TProbe = class(TRefObject)
    Bonus: Integer;
    destructor Destroy; override;
  end;

destructor TProbe.Destroy;
begin
  WriteLn('probe destroyed');
  inherited;
end;

function MakeFunc: TIntFunc;
var
  P: TProbe;
begin
  P := TProbe.Create;
  P.Bonus := 10;
  Result := function(X: Integer): Integer
    begin
      Result := X + P.Bonus;
    end;
end;

procedure Keep;
begin
  KeepFunc(MakeFunc());
end;

begin
  Keep;
  WriteLn('kept');
  DropFunc;
  WriteLn('after the call');
end.
