Feature: Test annotations
  Tags that skip a scenario, expect it to fail or give it more time, always or
  only under a condition.

  @skip
  Scenario: A skipped scenario never runs
    Given I am on "https://this-should-never-run.invalid"

  @slow
  Scenario: A slow scenario has three times as long
    Given I am on "/empty.html"
    Then the page title should be "Empty"

  @fail
  Scenario: A scenario that is known to fail passes by failing
    Given I am on "/empty.html"
    Then the page title should be "Another title"

  @skip(firefox)
  Scenario: Skipped in one browser
    Given I am on "/emulation.html"
    Then the element "#viewport-width" should have the text "1280"

  @skip(!chromium)
  Scenario: Skipped in all browsers but one
    Given I am on "/emulation.html"
    Then the element "#viewport-width" should have the text "1280"

  @skip(!linux)
  Scenario: Skipped on all systems but one
    Given I am on "/empty.html"

  @skip(env:FERRIDRIVER_SKIP_THIS_TEST)
  Scenario: Skipped when a variable is set
    Given I am on "/empty.html"

  @fixme(firefox)
  Scenario: To be fixed in one browser
    Given I am on "/emulation.html"
    Then the element "#viewport-width" should have the text "1280"

  # Expected to fail in Chromium alone, so other browsers have to skip it.
  @fail(chromium) @skip(!chromium)
  Scenario: Known to fail in one browser
    Given I am on "/empty.html"
    Then the page title should be "Another title"

  @skip(firefox+linux)
  Scenario: Skipped when both conditions hold
    Given I am on "/emulation.html"
    Then the element "#viewport-width" should have the text "1280"

  @needs:pdf
  Scenario: Run where the browser prints
    Given I am on "/empty.html"
    Then the page title should be "Empty"

  @needs:session.webkit
  Scenario: Skipped where the browser lacks a feature
    Given I am on "https://this-should-never-run.invalid"

  @slow(ci)
  Scenario: Slow in CI only
    Given I am on "/empty.html"

  @smoke @skip(firefox)
  Scenario: An annotation next to a tag
    Given I am on "/emulation.html"
    Then the element "#viewport-width" should have the text "1280"
