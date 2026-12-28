// puy-test: test-ext
// The `constructor` constraint and extension classes (`docs/spec/generics.md` 3.1): one without a
// `native` constructor, with or without methods, does not satisfy it (E0759), nor does one whose
// constructor takes arguments; one whose `native` constructor takes none does.
program ExtConstructorConstraint;

uses TestExt;

type
  TMaker<T: class, constructor> = class
    class function Make: T; static;
  end;

class function TMaker<T>.Make: T;
begin
  Result := T.Create;
end;

function Make<T: class, constructor>: T;
begin
  Result := T.Create;
end;

begin
  var A := TMaker<TTicket>.Make;
  var B := TMaker<TToken>.Make;
  var C := TMaker<TCounter>.Make;
  var D := TMaker<TGauge>.Make;
  var E := Make<TTicket>;
end.
