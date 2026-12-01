program Main;

// The `resourcestring`s of a used unit are read at run time like the program's own
// (semantics.md 3.6); each is in the resource string section once, under its full name
// (bytecode.md 3.2), and a name used through the unit's name reads the same entry.

uses Messages;

resourcestring
  SGreeting = 'Hello from the program';

begin
  WriteLn(SGreeting);
  WriteLn(Messages.SGreeting);
  WriteLn(Farewell);
  WriteLn(Messages.SGreeting + '!');
end.
