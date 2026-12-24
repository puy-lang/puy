program TemplatesErrors;

// The errors of Puy.Templates and their places (docs/spec/stdlib/Puy.Templates/README.md chapter
// 7): the syntax when a template is loaded, the rest when it is rendered.

uses
  Puy.Templates, System.Math, System.SysUtils;

var
  Engine: TTemplateEngine;

procedure Load(const Source: string);
begin
  try
    Engine.Parse(Source, 'page');
    WriteLn('loaded: ', Source);
  except
    on E: ETemplateSyntaxError do
      WriteLn(Source.Replace(#10, '\n'), ' => ', E.Message);
  end;
end;

procedure Render(const Source: string);
begin
  var L: TArray<Integer> := [1];
  var T := Engine.Parse(Source, 'page');
  try
    T.Render(['l', L, 'o', Engine, 'inf', Infinity]);
    WriteLn('rendered: ', Source);
  except
    on E: ETemplateError do
      WriteLn(Source, ' => ', E.ClassName, ' ', E.TemplateName, ' ', E.Line, ':', E.Column, ' ',
          E.Message);
  end;
end;

begin
  Engine := TTemplateEngine.Create([TTemplateMemoryLoader.Create.Add('bad', 'x'#10'{% if %}')
      .Add('loop', '{% include "loop" %}').Add('self', '{% extends "self" %}')
      .Add('ab', '{% block a %}{% block b %}{% endblock %}{% endblock %}')]);
  var Sources: TArray<string> := ['{{ }}', '{% %}', '{{ x y }}', '{{ a-b }}', '{{ x. }}', '{{ x..y }}', '{{ 5a }}',
      '{{ 1.2.3 }}', '{{ 99999999999999999999 }}', '{{ "a }}', '{{ x| }}', '{{ x|nope }}',
      '{{ x|upper:1 }}', '{{ x|cut }}', '{{ x|cut: "a" }}', 'a'#10'b {{ x|y }}', '{% load x %}',
      '{% if %}{% endif %}', '{% if a b %}{% endif %}', '{% if a and %}{% endif %}',
      '{% if == a %}{% endif %}', '{% if (a) %}{% endif %}', '{% if a = b %}{% endif %}',
      '{% if a <> b %}{% endif %}', '{% if a %}'#10'{% for b in c %}', '{% if a %}{% endfor %}',
      '{% if a %}{% else %}{% else %}{% endif %}', '{% if a %}{% else b %}{% endif %}',
      '{% endif %}', '{% for %}{% endfor %}', '{% for a %}{% endfor %}',
      '{% for a b in c %}{% endfor %}', '{% for a, in c %}{% endfor %}',
      '{% for a in %}{% endfor %}', '{% for a in b c %}{% endfor %}',
      '{% for a.b in c %}{% endfor %}', '{% with %}{% endwith %}', '{% with 1a=2 %}{% endwith %}',
      '{% block %}{% endblock %}', '{% block a %}{% endblock b %}',
      '{% block a %}{% endblock %}{% block a %}{% endblock %}', '{{ x }}{% extends "a" %}',
      '{% if x %}{% extends "a" %}{% endif %}', '{% extends %}', '{% extends "../a" %}',
      '{% include %}', '{% include "a" b %}', '{% include "a" with %}', '{% cycle %}',
      '{% cycle a %}', '{% firstof %}', '{% now %}', '{% autoescape x %}{% endautoescape %}',
      '{% comment %}', '{% verbatim %}{{ x }}'];
  for var S in Sources do
    Load(S);

  var Sources2: TArray<string> := ['{% for x in 5 %}{% endfor %}', '{% for a, b in l %}{% endfor %}',
      '{{ 1|divisibleby:0 }}', '{{ "x"|divisibleby:2 }}', '{{ o|json_script }}',
      '{% include "none" %}', '{% include none %}', '{% include "bad" %}', '{% include "loop" %}',
      '{% extends "self" %}', '{{ inf|json_script }}',
      '{% extends "ab" %}{% block b %}{% block a %}{{ block.super }}{% endblock %}{% endblock %}'];
  for var S in Sources2 do
    Render(S);

  // 100 tags inside one another, and not one more
  var Depths: TArray<Integer> := [100, 101];
  for var N in Depths do
  begin
    var S: string := 'x';
    for var I := 1 to N do
      S := '{% if 1 %}' + S + '{% endif %}';
    try
      WriteLn(N, ' ', TTemplate.Parse(S).Render);
    except
      on E: ETemplateSyntaxError do
        WriteLn(N, ' ', E.Message);
    end;
  end;
  var Long: string := 'a';
  for var I := 1 to 101 do
    Long := Long + ' or a';
  try
    TTemplate.Parse('{% if ' + Long + ' %}{% endif %}');
  except
    on E: ETemplateSyntaxError do
      WriteLn(E.Message);
  end;

  try
    Engine.GetTemplate('none');
  except
    on E: ETemplateNotFound do
      WriteLn(E.Message, ' ', E.Line);
  end;
  try
    TTemplate.Parse('').Render(['a']);
  except
    on E: EArgumentException do
      WriteLn(E.Message);
  end;
  try
    TTemplate.Parse('').Render([1, 'a']);
  except
    on E: EArgumentException do
      WriteLn(E.Message);
  end;
end.
