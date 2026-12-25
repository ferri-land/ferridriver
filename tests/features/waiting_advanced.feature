Feature: Steps wait
  What is not there yet is waited for.

  Background:
    Given I am on "/waiting.html"

  Scenario: Something appears
    When I click the "Add delayed element" button
    Then I should see "I appeared!"

  Scenario: Something changes
    Then I should see "Loading..."
    And I should see "Ready!"

  Scenario: Something can be used
    Then the "Initially disabled" field should be disabled
    When I click the "Enable input" button
    Then the "Initially disabled" field should be enabled

  Scenario: Something that takes longer
    When I click the "Add delayed element" button
    Then within 20 seconds, I should see "I appeared!"
