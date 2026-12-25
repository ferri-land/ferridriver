Feature: Dialogs

  Background:
    Given I am on "/dialog.html"

  Scenario: Accept
    Given I accept dialogs
    When I click the "Confirm" button
    Then a dialog should have said "Are you sure?"
    And the element "#output" should have the text "true"

  Scenario: Dismiss
    Given I dismiss dialogs
    When I click the "Confirm" button
    Then a dialog should have said "Are you sure?"
    And the element "#output" should have the text "false"

  Scenario: Answer, and change my mind
    Given I answer dialogs with "Ada"
    When I click the "Prompt" button
    Then a dialog should have said "Enter name:"
    And the element "#output" should have the text "Ada"
    When I dismiss dialogs
    And I click the "Prompt" button
    Then the element "#output" should have the text "null"
