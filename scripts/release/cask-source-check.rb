# frozen_string_literal: true

# The rendered cask's Ruby source, held to a closed list (task 048 G1, review r1 F5). The release
# workflow's `cask` and `dry-cask` jobs run it on the cask they rendered before any `brew` command
# loads that cask, and install-test.sh runs it on the cask it installs; Homebrew evaluates a cask
# file as Ruby, so this check reads the file through Ruby's own parser (Prism, as shipped with
# Homebrew's Ruby), never through a pattern over the text.
#
# usage: brew ruby scripts/release/cask-source-check.rb <cask.rb>...
# Every file must parse without errors and hold exactly one statement, the call
# `cask "openconnect-ui" do ... end`. Inside it, each statement is a call with no receiver whose
# name, positional arguments, keyword keys and block are on the CALLS list of the context it is in
# (the cask body, `livecheck`, `on_arm` / `on_intel`, `postflight_steps`, `if_path_exists` /
# `unless_path_exists`). Every argument value is a literal: a string (its interpolations only
# `#{version}`, `#{arch}` or `#{appdir}`), a symbol, true, false, an array of literals, or a hash
# whose keys are the symbols in HASH_KEYS and whose values are literals. Any other node — another
# call name, a receiver (`Kernel.system`), a backtick, a constant, a variable, an assignment, a
# block on a call that has none, `BEGIN`, a `caveats` or `preflight_steps` stanza, `depends_on
# cask:` — is refused. The values of the root-capable stanzas (app, postflight_steps, uninstall,
# zap, depends_on) are pinned separately by cask-sudo-check.mjs on Homebrew's JSON form.
# remove in postflight_steps: exactly one positional plain string literal equal to MARKER
# ("{{temp}}/ocui-helper-installed"), no keyword, no splat, no block, not inside a guard (task 048.01).
# Prints `cask-source-check: ok` once when every file passes; else one line per refused file,
# `cask-source-check: <file>: <line>: <reason>`, on stderr. Exit: 0 ok; 1 a refused file;
# 2 usage, an unreadable file or no Prism.

begin
  require "prism"
rescue LoadError
  warn "cask-source-check: Ruby has no Prism (run it with `brew ruby`)"
  exit 2
end

TOKEN = "openconnect-ui"

# The one path `remove` may name: the postflight's result marker (task 048.01).
MARKER = "{{temp}}/ocui-helper-installed"

# The names a string may interpolate (Homebrew's cask DSL readers).
INTERPOLATED = %i[version arch appdir].freeze

# Keys a nested hash (uninstall's and zap's `script:`) may hold.
HASH_KEYS = %i[executable args sudo].freeze

# Per context: call name => [positional argument kinds, keyword keys, block context or nil].
CALLS = {
  cask:       {
    arch:             [[], %i[arm intel], nil],
    version:          [[:str], [], nil],
    sha256:           [[], %i[arm intel], nil],
    url:              [[:str], [], nil],
    name:             [[:str], [], nil],
    desc:             [[:str], [], nil],
    homepage:         [[:str], [], nil],
    livecheck:        [[], [], :livecheck],
    depends_on:       [[], %i[macos], nil],
    on_arm:           [[], [], :on_arch],
    on_intel:         [[], [], :on_arch],
    app:              [[:str], [], nil],
    postflight_steps: [[], [], :steps],
    uninstall:        [[], %i[launchctl quit script], nil],
    zap:              [[], %i[script trash], nil],
  },
  livecheck:  {
    url:      [[:sym], [], nil],
    strategy: [[:sym], [], nil],
  },
  on_arch:    {
    depends_on: [[], %i[macos], nil],
  },
  steps:      {
    remove:             [[:marker], [], nil],
    run:                [[:str], %i[args sudo must_succeed stdout_path print_stdout], nil],
    if_path_exists:     [[:str], [], :guarded],
    unless_path_exists: [[:str], [], :guarded],
  },
  guarded:    {
    run: [[:str], %i[args sudo must_succeed stdout_path print_stdout], nil],
  },
}.freeze

# Raised with the node a refusal points at.
class Refused < StandardError
  attr_reader :line

  def initialize(node, why)
    @line = node.location.start_line
    super(why)
  end
end

def refuse(node, why)
  raise Refused.new(node, why)
end

# The statements of a StatementsNode or nil (an empty body); anything else is refused.
def statements(node, where)
  return [] if node.nil?
  refuse(node, "#{where}: #{node.type} is not a list of calls") unless node.is_a?(Prism::StatementsNode)

  node.body
end

def check_string(node)
  case node
  when Prism::StringNode
    nil
  when Prism::InterpolatedStringNode
    node.parts.each do |part|
      next check_string(part) if part.is_a?(Prism::StringNode)

      ok = part.is_a?(Prism::EmbeddedStatementsNode) &&
           (inner = statements(part.statements, "interpolation")).length == 1 &&
           plain_reader?(inner.first)
      refuse(part, "an interpolation other than \#{#{INTERPOLATED.join("}, \#{")}}") unless ok
    end
  else
    refuse(node, "#{node.type} is not a string literal")
  end
end

def plain_reader?(node)
  node.is_a?(Prism::CallNode) && node.receiver.nil? && node.arguments.nil? && node.block.nil? &&
    INTERPOLATED.include?(node.name)
end

def check_literal(node)
  case node
  when Prism::StringNode, Prism::InterpolatedStringNode
    check_string(node)
  when Prism::SymbolNode, Prism::TrueNode, Prism::FalseNode
    nil
  when Prism::ArrayNode
    node.elements.each { |e| check_literal(e) }
  when Prism::HashNode
    check_pairs(node.elements, HASH_KEYS, "a hash")
  else
    refuse(node, "#{node.type} is not a literal")
  end
end

def check_pairs(elements, keys, where)
  elements.each do |pair|
    refuse(pair, "#{where}: #{pair.type} is not a key: value pair") unless pair.is_a?(Prism::AssocNode)
    key = pair.key
    unless key.is_a?(Prism::SymbolNode) && keys.include?(key.unescaped.to_sym)
      allowed = keys.empty? ? "takes no keys" : "is not one of #{keys.join(", ")}"
      refuse(pair, "#{where}: key #{key.slice} #{allowed}")
    end
    check_literal(pair.value)
  end
end

def check_call(node, context)
  refuse(node, "#{context}: #{node.type} is not a call") unless node.is_a?(Prism::CallNode)
  refuse(node, "#{context}: #{node.slice[0, 40]} has a receiver") unless node.receiver.nil?
  spec = CALLS.fetch(context)[node.name]
  refuse(node, "#{context}: #{node.name} is not allowed (allowed: #{CALLS.fetch(context).keys.join(", ")})") if spec.nil?

  positional, keywords, block = spec
  args = node.arguments ? node.arguments.arguments : []
  pairs = args.last.is_a?(Prism::KeywordHashNode) ? args.last.elements : []
  args = args[0...-1] if args.last.is_a?(Prism::KeywordHashNode)
  unless args.length == positional.length
    refuse(node, "#{node.name}: #{args.length} positional arguments; allowed #{positional.length}")
  end
  args.zip(positional).each do |arg, kind|
    if kind == :sym
      refuse(arg, "#{node.name}: #{arg.type} is not a symbol") unless arg.is_a?(Prism::SymbolNode)
    elsif kind == :marker
      unless arg.is_a?(Prism::StringNode) && arg.unescaped == MARKER
        refuse(arg, "#{node.name}: the path is not #{MARKER.inspect}")
      end
    else
      check_string(arg)
    end
  end
  check_pairs(pairs, keywords, node.name.to_s)

  if block.nil?
    refuse(node, "#{node.name}: a block is not allowed") unless node.block.nil?
  else
    body = node.block
    refuse(node, "#{node.name}: needs a do ... end block") unless body.is_a?(Prism::BlockNode)
    refuse(body, "#{node.name}: block parameters are not allowed") unless body.parameters.nil?
    statements(body.body, node.name.to_s).each { |s| check_call(s, block) }
  end
end

def check_file(path)
  result = Prism.parse_file(path)
  unless result.errors.empty?
    error = result.errors.first
    return "#{error.location.start_line}: Ruby parse error: #{error.message}"
  end
  top = statements(result.value.statements, "the file")
  refuse(result.value, "the file holds #{top.length} statements; allowed: one cask") unless top.length == 1
  cask = top.first
  ok = cask.is_a?(Prism::CallNode) && cask.receiver.nil? && cask.name == :cask &&
       cask.arguments&.arguments&.length == 1 && cask.arguments.arguments.first.is_a?(Prism::StringNode) &&
       cask.arguments.arguments.first.unescaped == TOKEN && cask.block.is_a?(Prism::BlockNode) &&
       cask.block.parameters.nil?
  refuse(cask, "the statement is not cask \"#{TOKEN}\" do ... end") unless ok
  statements(cask.block.body, "cask").each { |s| check_call(s, :cask) }
  nil
rescue Refused => e
  "#{e.line}: #{e.message}"
end

if ARGV.empty?
  warn "usage: brew ruby scripts/release/cask-source-check.rb <cask.rb>..."
  exit 2
end
ARGV.each do |path|
  next if File.file?(path) && File.readable?(path)

  warn "cask-source-check: cannot read #{path}"
  exit 2
end
refused = ARGV.filter_map do |path|
  why = check_file(path)
  "cask-source-check: #{path}: #{why}" if why
end
if refused.empty?
  puts "cask-source-check: ok"
  exit 0
end
refused.each { |line| warn line }
exit 1
