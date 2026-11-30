// puy-test: test-ext, clock=0
// A task an extension starts in the finishing stage does not start: the future of
// ctx.spawn_call fails with EInvalidOperation (docs/spec/extensions.md 5.7, docs/spec/tasks.md 4).
program Main;

uses Finisher;

begin
  WriteLn('main');
end.
