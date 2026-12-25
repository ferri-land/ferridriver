Feature: Keyboard

  Scenario: Type into what is focused
    Given I am on "/input/textarea.html"
    When I focus the element "textarea"
    And I type "Line 1" into the element "textarea"
    And I press "Enter"
    And I press "Shift+A"
    Then the element "textarea" should contain "Line 1"
    And the element "textarea" should be focused
    When I press "Tab"
    Then the element "#input" should be focused
