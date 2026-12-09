# frozen_string_literal: true

# Test harness for release-cask-postflight.test.mjs (task 048.01): runs the cask's
# `postflight_steps`, as Homebrew's JSON form holds them, through Homebrew's own
# Homebrew::InstallSteps::Runner with a fake command class, so no process starts (Runner starts
# commands only through its `command:` object) and the paths it writes are under the test's
# scratch dir.
#
# usage: brew ruby scripts/tests/fixtures/postflight-run.rb <info.json> <scratch dir> <scenario json>
# scenario: {"temp": "shared"|"per-op",
#            "leftover": null|"file"|"symlink"|"dangling"|"dirlink"|"dir",
#            "ops": [{"phase": "install", "run": "ok"|"fail"} | {"phase": "uninstall"}, ...]}
#   shared   one {{temp}} dir for every op (a Homebrew older than 7.0.10: HOMEBREW_TEMP)
#   per-op   a fresh {{temp}} dir per op (Homebrew 7.0.10 and later: Cask#temp)
#   leftover planted at <first op's temp>/ocui-helper-installed before op 1: a file holding
#            "stale"; a link to <scratch>/target (holding "target"); a link to a missing
#            <scratch>/target; a link to the dir <scratch>/dir (holding keep = "keep"); a dir
#            holding keep = "keep"
#   run      the fake result of the install.sh step: ok = exit 0 with stdout "installed\n",
#            fail = a failed exit (sudo refused)
# A key or value outside these lists → exit 2 naming it, before any step runs.
# Prints one JSON line per op: {"error": message or null, "calls": [{"cmd", "sudo", "args"}],
# "printed": [args of each print_stdout call], "marker": true when anything (lstat) is at the
# op's <temp>/ocui-helper-installed after the op}.
require "install_steps"
require "json"
Pathname.activate_extensions!

def usage!(why)
  warn "postflight-run: #{why}"
  exit 2
end

usage!("usage: postflight-run.rb <info.json> <scratch dir> <scenario json>") unless ARGV.length == 3
info, scratch, scenario_text = ARGV
scratch = Pathname(scratch).realpath
scenario = JSON.parse(scenario_text)
usage!("scenario is not an object") unless scenario.is_a?(Hash)
extra = scenario.keys - %w[temp leftover ops]
usage!("unknown scenario key #{extra.first}") unless extra.empty?
TEMP_KINDS = %w[shared per-op].freeze
LEFTOVER_KINDS = [nil, "file", "symlink", "dangling", "dirlink", "dir"].freeze
usage!("unknown temp #{scenario["temp"].inspect}") unless TEMP_KINDS.include?(scenario["temp"])
usage!("unknown leftover #{scenario["leftover"].inspect}") unless LEFTOVER_KINDS.include?(scenario["leftover"])
ops = scenario["ops"]
usage!("ops is not a non-empty list") unless ops.is_a?(Array) && !ops.empty?
ops.each do |op|
  ok = op.is_a?(Hash) &&
       ((op.keys.sort == %w[phase run] && op["phase"] == "install" && %w[ok fail].include?(op["run"])) ||
        (op.keys == ["phase"] && op["phase"] == "uninstall"))
  usage!("unknown op #{op.to_json}") unless ok
end

doc = JSON.parse(File.read(info))
steps = doc.fetch("casks").fetch(0).fetch("artifacts").find { |a| a.key?("postflight_steps") }
           .fetch("postflight_steps").fetch(0).fetch("steps")

# The fake SystemCommand: records each call and returns the scenario's result.
class FakeCommand
  Result = Struct.new(:stdout, :ok) do
    def success? = ok
  end

  class << self
    attr_accessor :calls, :printed, :install_ok

    def run(command, args: [], sudo: false, print_stdout: false, **_)
      args = args.map(&:to_s)
      calls << { "cmd" => command.to_s, "sudo" => sudo, "args" => args }
      printed << args.join(" ") if print_stdout
      ok = !command.to_s.end_with?("/install.sh") || install_ok
      Result.new(ok ? "installed\n" : "", ok)
    end

    def run!(command, **kwargs) = run(command, **kwargs)
  end
end

Context = Struct.new(:appdir, :temp)
appdir = scratch/"apps"
(appdir/"OpenConnect UI.app/Contents/Resources/helper").mkpath
FileUtils.touch(appdir/"OpenConnect UI.app/Contents/Resources/helper/install.sh")
temp_of = ->(i) { scratch/(scenario["temp"] == "shared" ? "temp" : "temp-#{i}") }

first = temp_of.call(0)
first.mkpath
marker = first/"ocui-helper-installed"
case scenario["leftover"]
when "file"
  marker.write("stale\n")
when "symlink"
  (scratch/"target").write("target\n")
  File.symlink(scratch/"target", marker)
when "dangling"
  File.symlink(scratch/"target", marker)
when "dirlink"
  (scratch/"dir").mkpath
  (scratch/"dir/keep").write("keep\n")
  File.symlink(scratch/"dir", marker)
when "dir"
  marker.mkpath
  (marker/"keep").write("keep\n")
end

ops.each_with_index do |op, i|
  temp = temp_of.call(i)
  temp.mkpath
  FakeCommand.calls = []
  FakeCommand.printed = []
  FakeCommand.install_ok = op["run"] == "ok"
  error = nil
  begin
    Homebrew::InstallSteps::Runner.new(context: Context.new(appdir.to_s, temp.to_s), command: FakeCommand)
                                  .run(steps, phase: op["phase"].to_sym)
  rescue => e
    error = e.message
  end
  at = temp/"ocui-helper-installed"
  puts JSON.generate("error" => error, "calls" => FakeCommand.calls, "printed" => FakeCommand.printed,
                     "marker" => at.exist? || at.symlink?)
end
