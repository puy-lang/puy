unit Messages;

// A `resourcestring` of a unit's interface and one of its implementation (semantics.md 3.6):
// both are read at run time under the unit's name, from the unit and from a program that uses
// it.

interface

resourcestring
  SGreeting = 'Hello from the unit';

function Farewell: string;

implementation

resourcestring
  SFarewell = 'Goodbye from the unit';

function Farewell: string;
begin
  Result := SFarewell;
end;

end.
