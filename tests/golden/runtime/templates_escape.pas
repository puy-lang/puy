program TemplatesEscape;

// HTML escaping (docs/spec/stdlib/Puy.Templates/README.md 4.4): what is escaped, and which
// filters keep a safe string safe.

uses
  Puy.Templates, System.SysUtils;

begin
  var L: TArray<string> := ['<i>', 'b'];
  var C := TTemplateContext.Create(['x', '<b a="1">&''</b>', 'n', '1'#10'<']);
  C['m'] := '*a* <b> [x](javascript:y)';
  C.Add('l', L);
  C['s'] := TTemplate.MarkSafe('<hr>');
  var Expressions: TArray<string> := ['x', 's', '"<c>"', 'none|default:"<c>"', 'x|safe', 'x|escape', 'x|escape|escape',
      'x|force_escape|force_escape', 'x|safe|escape', 'x|safe|force_escape', 's|lower', 's|upper',
      's|capfirst', 's|title', 's|cut:"h"', 's|cut:";"', 's|slice:":2"', 's|truncatechars:3',
      's|truncatewords:1', 's|striptags', 's|add:"<p>"', 's|add:x', 's|first', 's|default:"-"',
      'l|join:"<"', 'l|join:x', 'l|safeseq|join:"<"', 'l|first', 'l', 'n|linebreaks',
      'n|linebreaksbr', 'n|safe|linebreaks', 'x|striptags', 'm|markdown', 'm|safe|markdown', 'none|markdown', 'x|json_script:"i<d"',
      'l|json_script'];
  for var E in Expressions do
    WriteLn(E, ' => ', TTemplate.Parse('{{ ' + E + ' }}').Render(C).Replace(#10, '\n'), ' | ',
        TTemplate.Parse('{% autoescape off %}{{ ' + E + ' }}{% endautoescape %}').Render(C)
            .Replace(#10, '\n'));
  WriteLn(TTemplate.EscapeHtml('a<b>&"''c'), TTemplate.EscapeHtml(''), TTemplate.EscapeHtml('d'));
end.
