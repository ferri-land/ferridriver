Feature: Descriptions
  A feature, a rule and a scenario can each be described in as many lines as
  it takes. They are no steps.

  Scenario: A described scenario
    This is about the title of the page.
    It has two lines.

    Given I am on "/example-domain.html"
    Then the page title should be "Example Domain"

  Rule: A described rule
    What the scenarios below have in common.

    Scenario: A described scenario in it
      This one is about the heading.

      Given I am on "/example-domain.html"
      Then I should see the "Example Domain" heading
